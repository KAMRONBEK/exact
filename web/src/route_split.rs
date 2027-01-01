use crate::control_emission::pick;
use crate::events::Template;
pub(crate) use crate::plan::literal_string as literal_value;
use crate::{census::Census, native_route::Reason, plan::Plan, projection::props};
use exact_core_engine::{style_snapshot::SsrOccurrence, DevStyleSnapshot, SsrNode, SsrViewId};
use exact_kernel_style::PropId;
use exact_plan::{Items, RoutePresentation, RouteSplitsRow, Value};

#[path = "route_split_sheets.rs"]
mod sheets;
#[path = "route_split_storage.rs"]
mod storage;
use sheets::sheet_rows;
pub(crate) use sheets::{
    has_sheet_preferences, limits_stops, owns_stops, presents_declared, sheet_notes, sheet_runtime,
    sheet_selector, sheet_style,
};

const SPLIT_MINIMUM_PX: u16 = 900;

pub(crate) fn pane(plan: &Plan, site: usize) -> bool {
    props::has_prop(plan, site, PropId::NavigationKey)
        && !props::has_prop(plan, site, PropId::NavigationBack)
}

// A shared component body has no binding for the caller's visit. Only a use
// directly in the stack supplies a pane. An intervening element owns it instead.
pub(crate) fn visit_depth(plan: &Plan, site: &exact_plan::ComponentUsesRow) -> Option<u64> {
    if plan.route_splits.is_empty() || site.parent.is_some() {
        return None;
    }
    stack_depth(plan, site.arm)
}

fn stack_depth(plan: &Plan, arm: Option<exact_plan::ArmsId>) -> Option<u64> {
    for (depth, (_, id)) in plan.arm_path(arm).enumerate() {
        let region = plan.region(id);
        if region.kind == exact_plan::RegionKind::Each {
            return crate::route_scroll::entries(plan, id, false).map(|_| depth as u64);
        }
        if region.parent.is_some() {
            break;
        }
    }
    None
}

/// Whether `node` is a page of a stack: it has a key and stands in a loop over visits, with no
/// element between. The key can be the author's, which need not read the visit. A page that
/// provides values draws the next visit in a loop of its own inside that one.
pub(crate) fn visit_page(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    if node.parent.is_some() || crate::plan::first_prop(plan, node, PropId::NavigationKey).is_none()
    {
        return false;
    }
    for (_, id) in plan.arm_path(node.arm) {
        if crate::route_scroll::visits(plan, id).is_some() {
            return true;
        }
        if plan.region(id).parent.is_some() {
            break;
        }
    }
    false
}

// Two entries can have the same URL. The stack row identifies the visit.
pub(crate) fn visit_entry(
    plan: &Plan,
    scope: &crate::expr::Scope,
    arm: Option<exact_plan::ArmsId>,
) -> Option<String> {
    scope.row_item(plan, stack_depth(plan, arm)?)
}

pub(crate) fn cold_visit_key(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
    site: exact_plan::NodesId,
) -> Option<exact_kernel_style::PropValue> {
    use exact_core_engine::style_snapshot::SsrOccurrence::{Component, Fill, Row};
    let mut visit = node.props.str(PropId::NavigationKey).is_some();
    if plan.route_splits.is_empty()
        || !visit && crate::mode::parent(plan, &plan.node(site)).is_some()
    {
        return None;
    }
    for step in runner.view_occurrences(node.id).rev() {
        match step {
            Component(id) => visit = visit_depth(plan, plan.component_use(id)).is_some(),
            Row(region, Value::Number(id), _) if visit => {
                crate::route_scroll::entries(plan, region, false)?;
                // A slot fill has its caller's frames but a different DOM parent.
                let stack = plan.region(region);
                let host = crate::mode::dom_parent(plan, stack.parent, stack.arm);
                return (node.parent.and_then(|id| runner.view_site(id)) == host)
                    .then(|| id.to_string().into());
            }
            Row(..) => return None,
            Fill(..) => {}
        }
    }
    None
}

/// The visit of a pane, else the key its author gave it.
fn cold_pane_key(plan: &Plan, runner: &DevStyleSnapshot, pane: &SsrNode<'_>) -> Option<String> {
    let site = runner.view_site(pane.id);
    let visit = site.and_then(|site| cold_visit_key(plan, runner, pane, site));
    let key = visit.as_ref().and_then(|visit| visit.as_str());
    Some(key.or(pane.props.str(PropId::NavigationKey))?.to_owned())
}

pub(crate) fn cold_top(plan: &Plan, runner: &DevStyleSnapshot, visit: &str) -> bool {
    selected_stack(plan, runner)
        .and_then(|stack| stack.last())
        .and_then(visit_key)
        .as_deref()
        == Some(visit)
}

pub(crate) fn cold_shell_top(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
    covered: impl Fn(exact_plan::NodesId, &str) -> bool,
) -> bool {
    node.child_nodes().any(|child| {
        let Some(site) = runner.view_site(child.id) else {
            return false;
        };
        if let Some(visit) = cold_visit_key(plan, runner, &child, site) {
            return visit.as_str().is_some_and(|id| cold_top(plan, runner, id));
        }
        child
            .props
            .str(PropId::NavigationKey)
            .is_some_and(|key| !covered(site, key))
    })
}

pub(crate) fn default_binding(
    plan: &exact_plan::Plan,
    prop: PropId,
    expr: exact_plan::Code,
) -> bool {
    browser_default(prop, || literal_value(plan, expr))
}

pub(crate) fn browser_default<'a>(
    property: PropId,
    value: impl FnOnce() -> Option<&'a str>,
) -> bool {
    match property {
        PropId::NavigationSplit => value() == Some("none"),
        PropId::NavigationHistory => value() == Some("back forward"),
        _ => false,
    }
}

/// The width of a pane that is a column of its own, on a stack without a declared split.
pub(crate) fn width(plan: &Plan, site: usize) -> Option<f64> {
    if !plan.route_splits.is_empty() || !pane(plan, site) {
        return None;
    }
    let width = props::direct(plan, site, PropId::NavigationSplit)?
        .trim()
        .parse::<f64>()
        .ok()?;
    (width > 0.0 && width.is_finite()).then_some(width)
}

pub(crate) fn bound_width(plan: &Plan, site: usize) -> bool {
    plan.route_splits.is_empty()
        && pane(plan, site)
        && props::binding(plan, site, PropId::NavigationSplit)
            .is_some_and(|b| literal_value(plan, b.expr).is_none())
}

/// What a pane asks for to hide its column.
const COLLAPSED: &str = "collapsed";

/// Whether this pane of a declared split asks for a width of its own (LLP 1212.003 D1).
pub(crate) fn asks(plan: &Plan, site: usize) -> bool {
    !plan.route_splits.is_empty()
        && pane(plan, site)
        && props::binding(plan, site, PropId::NavigationSplit).is_some_and(|b| {
            literal_value(plan, b.expr).is_none_or(|value| {
                let width = value.trim().parse::<f64>();
                value == COLLAPSED || width.is_ok_and(|w| w > 0. && w.is_finite())
            })
        })
}

pub(crate) fn any_asks(plan: &Plan) -> bool {
    (0..plan.nodes.len()).any(|site| asks(plan, site))
}

/// The pairs a URL can open before activation, the enclosing split first.
fn nested(plan: &exact_plan::Plan) -> impl Iterator<Item = (&RouteSplitsRow, &RouteSplitsRow)> {
    plan.route_splits.iter().flat_map(move |parent| {
        let within = move |child: &&RouteSplitsRow| {
            super::declared_ancestors(plan, child.route.0 as usize)
                .any(|i| i == parent.route.0 as usize)
        };
        let children = plan.route_splits.iter().filter(within);
        children.map(move |child| (parent, child))
    })
}

/// Whether two lists at the given widths can leave no room for the detail.
/// The compiler refuses a single list that does.
fn crowded(pair: (&RouteSplitsRow, &RouteSplitsRow), width: fn(&RouteSplitsRow) -> u32) -> bool {
    let (parent, child) = pair;
    let lists = width(parent).saturating_add(width(child));
    lists.saturating_add(2) > threshold(parent).max(threshold(child))
}

/// A live stack can visit any list twice. If two lists overflow together, two visits
/// to the wider one overflow at its own threshold too.
fn overflows(plan: &Plan) -> bool {
    let least = |s: &RouteSplitsRow| if s.max_pane == 0 { s.width } else { s.min_pane };
    plan.route_splits.iter().any(|s| crowded((s, s), least))
}

pub(crate) fn pane_width(plan: &Plan, site: usize, attrs: &mut Vec<String>) -> bool {
    if let Some(width) = width(plan, site) {
        attrs.push(format!("'data-route-list':splitActive?'{width}':''"));
    } else if bound_width(plan, site) {
        attrs.push("'data-route-width':splitActive||null".into());
    } else {
        return false;
    }
    true
}

pub(crate) fn pane_row(row: String, key: Option<String>, width: Option<String>) -> String {
    if let Some(value) = width {
        format!("((splitActive)=>({row}))(routeWidth({value}))")
    } else if let Some(key) = key {
        format!("((splitActive)=>({row}))(String(nav.stack[0][0])===({key}))")
    } else {
        row
    }
}

pub(crate) fn bound(plan: &Plan) -> bool {
    *plan.facts.bound_split.get_or_init(|| {
        has_declaration(plan) && (0..plan.nodes.len()).any(|i| bound_width(plan, i))
    })
}

pub(crate) fn is_placeholder(plan: &Plan, site: usize) -> bool {
    props::direct(plan, site, PropId::NavigationSplit) == Some("placeholder")
}

pub(crate) fn push_placeholder_attr(
    split: bool,
    plan: &Plan,
    site: usize,
    prop: PropId,
    attrs: &mut Vec<String>,
) {
    if split && prop == PropId::NavigationSplit && is_placeholder(plan, site) {
        attrs.push("'data-route-split-empty':''".into());
    }
}

pub(crate) fn selected(plan: &Plan) -> bool {
    plan.router.is_some()
        && (bound(plan)
            || !plan.route_splits.is_empty()
            || has_declaration(plan)
                && (0..plan.nodes.len()).any(|site| width(plan, site).is_some()))
}

/// Unified split-activation predicate (`LLP 1212.002` D4): active on standalone
/// and `--embed` builds, suppressed only for light-DOM `--fragment` snippets.
pub(crate) fn active(plan: &Plan, census: &Census) -> bool {
    census.fragment.is_none() && selected(plan)
}

/// A resize can reveal a pane with cached bindings even on a page without actions.
pub(crate) fn watched(plan: &Plan) -> bool {
    plan.facts.split_navigation
        && !plan.route_splits.is_empty()
        && plan.facts.cold_region.is_none()
        && (plan.facts.binding_graph.get() || plan.reads_split())
}

pub(crate) fn editor(plan: &Plan) -> bool {
    plan.facts.split_navigation
        && !plan.route_splits.is_empty()
        && crate::active::departing_field(plan)
        && crate::plan::has_prop(plan.view_bindings(), PropId::Autofocus)
}

pub(super) fn composition(plan: &Plan) -> bool {
    use exact_plan::EventKind::{Blur, Change};

    editor(plan)
        && plan.view_nodes().any(|(site, node)| {
            props::has_prop(plan, site, PropId::Autofocus)
                && crate::control::tracks_composition(plan, site, &node)
                && plan
                    .events(&node)
                    .any(|event| matches!(event, Blur | Change))
        })
}

/// True when any declarative split pane opts into user resizing (`minPane`/`maxPane`).
pub(crate) fn has_resizable(plan: &Plan) -> bool {
    plan.route_splits.iter().any(|s| s.max_pane > s.min_pane)
}

/// Keep the dividers, which are no rows, when the row patch reads its children.
pub(crate) fn keep_rails(dom: &mut String, viewport_lists: bool) -> Result<(), String> {
    // A style write clears the measured widths. A layout read before the
    // commit would then clamp a strip against the default divider position.
    dom.before(
        "if(row.text!==undefined){",
        "routeSplitRestore(node,row.attrs.style);",
    )?;
    // The viewport scan and cursor both skip rails because they have no row key.
    if viewport_lists {
        return Ok(());
    }
    dom.before(
        crate::control_emission::CLAIM,
        "if(node.dataset.routeSplitRail===undefined)",
    )?;
    dom.after(
        "for(const row of rows){",
        "while(cursor&&cursor.dataset.routeSplitRail!==undefined)cursor=cursor.nextElementSibling;",
    )?;
    Ok(())
}

pub(crate) fn changes_pages(plan: &Plan) -> bool {
    compact_sheets(plan) || stacked_sheets(plan)
}

/// Give a page a new element when a resize or restored stack changes its presentation. Its contents move
/// into it, and keep the focus and their scroll positions where the browser has `moveBefore`.
pub(crate) fn change_pages(dom: &mut String) -> Result<(), String> {
    dom.patch(
        "if(!node){node=document.createElement(row.tag);",
        "const was=routeSheetWas(node,row);if(was)node=null;if(!node){node=document.createElement(row.tag);\
if(was)[node,cursor]=routeSheetMove(was,node,cursor);",
    )
}

fn has_declaration(plan: &Plan) -> bool {
    crate::plan::has_prop(plan.bindings.iter(), PropId::NavigationSplit)
}

pub(crate) fn unwitnessed(
    plan: &Plan,
    documents: &[(String, String)],
) -> Result<Option<usize>, Box<exact_diag::Diagnostic>> {
    if plan.router.is_none() || !has_declaration(plan) {
        return Ok(None);
    }
    let mut missing: std::collections::BTreeSet<_> = (0..plan.nodes.len())
        .filter(|&site| width(plan, site).is_some())
        .collect();
    for (url, _) in documents {
        if missing.is_empty() {
            break;
        }
        let runner = crate::projection::boot(exact_plan::Plan::clone(plan), url)?;
        let mut nodes = runner.roots();
        while let Some(id) = nodes.pop() {
            let node = runner.view_node(id).expect("a mounted node");
            nodes.extend(node.child_nodes().map(|child| child.id));
            if let Some(site) = runner.view_site(id) {
                let site = site.0 as usize;
                if missing.contains(&site) {
                    if !stack_root(&node, &runner) {
                        return Ok(Some(site));
                    }
                    missing.remove(&site);
                }
            }
        }
    }
    Ok(missing.first().copied())
}

pub(crate) fn owns_property(plan: &Plan, site: usize, property: PropId) -> bool {
    property == PropId::NavigationSplit
        && (width(plan, site).is_some()
            || bound_width(plan, site)
            || asks(plan, site)
            || is_placeholder(plan, site)
            || pane(plan, site) && props::direct(plan, site, property) == Some("none"))
}

/// True when `site` is a route pane carrying a `navigationPresentation` binding (literal or
/// conditional, e.g. `navigationPresentation="modal"` or `navigationPresentation=(e.name=="add"?"modal":"")`).
pub(crate) fn owns_modal_presentation(plan: &Plan, site: usize) -> bool {
    pane(plan, site) && props::has_prop(plan, site, PropId::NavigationPresentation)
}

/// True when any route pane in `plan` authors `navigationPresentation`.
pub(crate) fn has_route_modal(plan: &Plan) -> bool {
    plan.router.is_some() && (0..plan.nodes.len()).any(|site| owns_modal_presentation(plan, site))
}

/// Whether a page that asks for its presentation or its own column names its visit. A repeated sound
/// goes on or ends by it (`sounds.js`), and so does what `visitVisible()` says of the pages below
/// (`route-covered.js`). A split finds by it the page that asks for `push` in place of a modal.
pub(crate) fn names_visit(plan: &Plan, site: usize) -> bool {
    let covered = super::covered::enabled(plan);
    let split = selected(plan) && has_presentation(plan);
    owns_modal_presentation(plan, site)
        && (crate::commands::selected(plan).sound_loops || covered || split)
        || covered && (width(plan, site).is_some() || bound_width(plan, site))
}

fn can_open_fullscreen(plan: &Plan) -> bool {
    plan.routes
        .iter()
        .any(|r| r.presentation == RoutePresentation::FullScreen)
        || (0..plan.nodes.len()).any(|site| {
            owns_modal_presentation(plan, site)
                && props::binding(plan, site, PropId::NavigationPresentation)
                    .is_some_and(|b| literal_value(plan, b.expr).is_none_or(|v| v == "fullscreen"))
        })
}

/// Whether a declared route opens as anything other than a pushed page.
pub(crate) fn has_presentation(plan: &Plan) -> bool {
    use exact_plan::RoutePresentation::{Peer, Push};
    plan.routes
        .iter()
        .any(|route| !matches!(route.presentation, Push | Peer))
}

pub(crate) fn declared_sheets(plan: &Plan) -> bool {
    !plan.facts.route_options.sheets.is_empty()
}

pub(crate) fn stacked_sheets(plan: &Plan) -> bool {
    plan.facts.route_options.sheets.len() > 1
}

/// Whether the route is a sheet in a compact window and a pushed page in a wider one.
pub(crate) fn compact_sheet(route: &exact_plan::RoutesRow) -> bool {
    route.presentation == exact_plan::RoutePresentation::ModalOnCompact
}

/// An embed has no sheet dialogs, but narrowing its split can uncover a cached presenter.
pub(crate) fn compact_presenter(plan: &Plan) -> bool {
    (declared_sheets(plan) || plan.facts.route_options.embedded && watched(plan))
        && plan.routes.iter().any(|route| compact_sheet(&route))
}

/// Whether the width of the window can make a declared route a sheet.
pub(crate) fn compact_sheets(plan: &Plan) -> bool {
    declared_sheets(plan) && plan.routes.iter().any(|route| compact_sheet(&route))
}

/// The pages that can ask to open over the page below, which then still shows.
fn overlay_sites<'a>(plan: &'a Plan) -> impl Iterator<Item = usize> + 'a {
    (0..plan.nodes.len()).filter(|&site| {
        plan.router.is_some()
            && owns_modal_presentation(plan, site)
            && props::binding(plan, site, PropId::NavigationPresentation).is_some_and(|b| {
                literal_value(plan, b.expr).is_none_or(|v| matches!(v, "modal" | "sheet"))
            })
    })
}

pub(crate) fn asks_overlay(plan: &Plan) -> bool {
    overlay_sites(plan).next().is_some()
}

/// Whether the page on top can be one that asks to open over the page below. Only the commit tells
/// what a page that opens asks for. With `alone`, a page that the runtime of declared sheets
/// presents is none.
fn asks_on_top(plan: &Plan, alone: bool) -> Option<String> {
    let mut names = std::collections::BTreeSet::new();
    for site in overlay_sites(plan) {
        let node = plan.node(exact_plan::NodesId(site as u32));
        let routes = exact_core_plan::native_tables::page_routes(plan, &node, |_| true);
        if routes.is_empty() {
            return Some(
                if watches_asks(plan) {
                    ASKS_OVER
                } else {
                    "true"
                }
                .into(),
            );
        }
        let declared = alone && presents_declared(plan, site);
        let sheets = &plan.facts.route_options.sheets;
        let names_of = routes.iter().map(|route| plan.str(route.name));
        names.extend(names_of.filter(|&name| !declared || !sheets.contains(name)));
    }
    let names = serde_json::to_string(&names).expect("route names are strings");
    (names != "[]").then(|| {
        let over = pick(watches_asks(plan), format!("&&{ASKS_OVER}"));
        format!("{names}.includes(routeTop()[1]){over}")
    })
}

const ASKS_OVER: &str = "routeAsksOver()";

/// Whether the document keeps what the page on top asks for, in `routeOver`: a page can compute it,
/// and change it while it is open.
pub(crate) fn watches_asks(plan: &Plan) -> bool {
    let presentation = |site| props::direct(plan, site, PropId::NavigationPresentation);
    (plan.facts.binding_graph.get() || selected(plan))
        && !top_only(plan)
        && overlay_sites(plan).any(|site| presentation(site).is_none())
}

/// Keep what the page on top asked for in the last commit, so that a page it covers does no work.
/// When it then asks to open over the page below, that page catches up in a turn of its own.
pub(crate) fn watch_asks(plan: &Plan, js: &mut String) {
    if watches_asks(plan) {
        js.push_str(
            "let routeOver,routeOverTop;function routeAsksOver(){return routeTop()[0]!==routeOverTop||routeOver;}\
const overCommit=commitView;commitView=(...args)=>{overCommit(...args);const id=routeTop()[0],\
over=!!r.querySelector(':is([navigationpresentation=modal],[navigationpresentation=sheet]):not([inert])');\
if(over&&!routeOver&&id===routeOverTop)queueMicrotask(()=>turn(()=>{}));routeOver=over;routeOverTop=id;};",
        );
    }
}

/// Whether `visit`, a page that is not on top, shows below a modal, in a document that keeps it. A
/// declared sheet that opened as a whole page shows nothing below.
pub(crate) fn beneath(plan: &Plan, visit: &str) -> Option<String> {
    if top_only(plan) {
        return None;
    }
    let asks = asks_on_top(plan, true).map(|asks| match asks.as_str() {
        "true" => format!("nav.stack.at(-2)?.[0]==={visit}[0]"),
        _ => format!("nav.stack.at(-2)?.[0]==={visit}[0]&&{asks}"),
    });
    // A split places its own columns, and `routeSplitUnder` answers there.
    let sheets = declared_sheets(plan) && plan.route_splits.is_empty();
    let under = sheets.then(|| format!("routeUnder({visit})"));
    let tests: Vec<_> = asks.into_iter().chain(under).collect();
    (!tests.is_empty()).then(|| format!("({})", tests.join("||")))
}

pub(crate) fn visit_by_key(plan: &Plan, key: &str, name_only: bool) -> String {
    if super::expanded(plan) {
        let field = pick(name_only, "[1]");
        format!(
            "(id=>{{for(const [,s] of nav[1])for(const v of s)\
             if(String(v[0])===id)return v{field}}})({key})"
        )
    } else {
        let field = pick(name_only, "?.[1]");
        format!("(id=>nav.stack.find(v=>String(v[0])===id){field})({key})")
    }
}

pub(crate) fn form_attrs(
    plan: &Plan,
    site: usize,
    code: exact_plan::Code,
    scope: &crate::expr::Scope,
    key: &str,
) -> String {
    if !has_sheet_preferences(plan) || !owns_modal_presentation(plan, site) {
        return String::new();
    }
    let mut rows = serde_json::Map::new();
    for (name, width, fitted, placement) in sheet_rows(plan, site) {
        let mut row = serde_json::json!({});
        if width > 0. {
            row["data-sheet-width"] = width.to_string().into();
        }
        if let Some(word) = placement {
            row["data-sheet-placement"] = word.into();
        }
        if fitted {
            row["navigationdetent"] = "fit-content".into();
        }
        rows.insert(name.to_owned(), row);
    }
    let forms = serde_json::Value::Object(rows);
    let entry = crate::route_scroll::entry_depth(plan, code).and_then(|depth| {
        crate::route_scroll::entries(plan, scope.frame_region(depth)?, false)?;
        scope.row_item(plan, depth)
    });
    let name = match entry {
        Some(item) => format!("{item}[1]"),
        None if top_only(plan) => {
            format!("(id=>String(routeTop()[0])===id?routeTop()[1]:null)({key})")
        }
        None => visit_by_key(plan, key, true),
    };
    let clear = pick(!owns_stops(plan, site), ",navigationdetent:null");
    let placement = pick(
        !plan.route_sheet_placements.is_empty(),
        ",'data-sheet-placement':null",
    );
    format!(",'data-sheet-width':null{placement}{clear},...$p==='modal'&&({forms})[{name}]")
}

// Cold regions and stateless URL readers expose just one visit. A fixed
// document that reads only the top visit needs no serialized stack either.
pub(crate) fn top_only(plan: &Plan) -> bool {
    if plan.facts.cold_region.is_some() {
        return true;
    }
    if super::activated(plan, plan.facts.development) {
        return !plan.facts.development && !super::stateful(plan);
    }
    let ops = crate::active::reached(plan);
    ops.top && !ops.stack && !ops.record
}

pub(crate) fn modal_attrs(value: &str, key: &str, role: bool, sizing: &str) -> String {
    let dialog = pick(!role, ",role:m?'dialog':null,'aria-modal':m?'true':null");
    // A stack row can already bind v in the size expression.
    let mode = if sizing.is_empty() { "v" } else { "$p" };
    format!("...(({mode},m={mode}==='modal'||{mode}==='sheet'||{mode}==='fullscreen')=>({{navigationpresentation:{mode},'data-route-modal':m?{key}:null{dialog}{sizing}}}))({value})")
}

/// Compact Escape-key dismissal runtime for modal route panes (`LLP 1245`, P9: 0 B when unused).
pub(crate) fn modal_escape_js(plan: &Plan) -> String {
    let modal = pick(crate::events::modal_keys(plan), "e._keyModal||");
    let back = "turn(()=>{nav=routeMove('back',nav);})";
    let back = match plan.facts.route_options.slide {
        true => format!("routeSlide(()=>{back})"),
        false => back.into(),
    };
    format!("addEventListener('keydown',e=>{{if(e.key!=='Escape'||e.defaultPrevented||{modal}r.querySelector('dialog:modal,:popover-open'))return;if(r.querySelector('[data-route-modal]:not([inert])')){{e.preventDefault();{back};}}}});")
}

/// Append cold HTML attributes for a modal route pane (`data-route-modal`, `role="dialog"`, `aria-modal="true"`).
pub(crate) fn append_cold_modal_attrs(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    site: usize,
    node: &exact_core_engine::SsrNode<'_>,
    visit: Option<&str>,
    attrs: &mut String,
) {
    if owns_modal_presentation(plan, site)
        && node
            .props
            .str(PropId::NavigationPresentation)
            .is_some_and(|v| matches!(v, "modal" | "sheet" | "fullscreen"))
    {
        attrs.push_str(" data-route-modal=\"\"");
        if let Some(key) = node.props.str(PropId::NavigationKey).filter(|_| {
            node.props.str(PropId::NavigationPresentation) == Some("modal")
                && has_sheet_preferences(plan)
        }) {
            let key = visit.unwrap_or(key);
            let name = tabs(plan, runner).and_then(|tabs| {
                tabs.flat_map(|tab| tab.stack.iter())
                    .find(|visit| visit_key(visit).as_deref() == Some(key))
                    .and_then(visit_route_name)
            });
            if let Some((_, width, fit, placement)) =
                sheet_rows(plan, site).find(|(route, _, _, _)| Some(*route) == name)
            {
                if width > 0. {
                    attrs.push_str(&format!(r#" data-sheet-width="{width}""#));
                }
                if let Some(word) = placement {
                    attrs.push_str(&format!(r#" data-sheet-placement="{word}""#));
                }
                attrs.push_if(fit, " navigationdetent=\"fit-content\"");
            }
        }
        attrs.push_if(
            node.props.str(PropId::AccessibilityRole).is_none(),
            " role=\"dialog\" aria-modal=\"true\"",
        );
    }
}

fn threshold(split: &exact_plan::RouteSplitsRow) -> u32 {
    match split.min_width {
        0 => exact_route::ViewportGeometry::COMPACT_MAX_PX,
        width => width,
    }
}

pub(crate) fn read_route(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
) -> Option<exact_plan::RoutesId> {
    let shape = plan.type_(row.ty);
    if plan.str(shape.name) != exact_plan::Plan::SPLIT_READ {
        return None;
    }
    let field = plan.field(shape.fields.iter().next()?);
    let index = plan.str(field.name).parse::<usize>().ok()?;
    Some(plan.route_splits.get(index)?.route)
}

fn min_query(plan: &Plan) -> String {
    let min_px = plan
        .route_splits
        .iter()
        .map(threshold)
        .min()
        .unwrap_or(u32::from(SPLIT_MINIMUM_PX));
    format!("(min-width:{min_px}px)")
}

// A cold list cannot carry HTML inert because it may open wide. Where CSS
// interactivity is unavailable, hide focus targets without expanding rows
// or columns that the table layout has collapsed.
const LIST_COVER: &str = "clip-path:polygon(0 0)!important;interactivity:inert!important;\
@supports not (interactivity:inert){:is(&,& *):not(thead,tbody,tfoot,tr,col,colgroup){visibility:hidden!important}}";

const SPLIT_HOST: &str = "[data-route-split-host],:has(>[data-exact-visit])";

pub(crate) fn style_for(plan: &Plan, embed: bool) -> String {
    if !selected(plan) {
        return String::new();
    }
    // Only the split's inline axis is fixed. Leave content height intrinsic.
    let container = pick(
        plan.facts.container_units.get(),
        "container-type:inline-size;",
    );
    let sheet = sheet_selector(plan).filter(|_| !embed);
    let lower = pick(stacked_sheets(plan), ",+dialog[data-route-sheet]:modal");
    let sheet_ex = sheet.map_or_else(String::new, |s| {
        format!(",:has(+[data-route-top=true]{s}{lower})")
    });
    let sheet_not = sheet.map_or_else(String::new, |s| {
        format!(":not(:has(+[data-route-top=true]{s}{lower}))")
    });
    // A covered page takes no room beside the page on top (LLP 1172.007.000 D6).
    let flow = crate::output::page_in_flow(plan);
    let cover = |selector: &str| pick(flow, crate::output::out_of_flow(plan, selector, true));
    if !plan.route_splits.is_empty() {
        #[derive(Default)]
        struct Layout {
            widths: Vec<u32>,
            nested: Vec<(u32, u32, u32, bool)>,
        }
        let mut by_min = std::collections::BTreeMap::<_, Layout>::new();
        for split in &plan.route_splits {
            let layout = by_min.entry(threshold(split)).or_default();
            if !layout.widths.contains(&split.width) {
                layout.widths.push(split.width);
            }
        }
        // The last page before the first modal still owns the split geometry.
        let modal = has_route_modal(plan) || has_presentation(plan);
        let base = pick(modal, ",[data-route-base]");
        let page = if modal {
            ":is([data-route-base],[data-route-top=true]:not([data-route-base]~*))"
        } else {
            "[data-route-top=true]"
        };
        let mut style = format!(
            "@layer{{[data-route-top]{{transition-behavior:normal!important}}\
[data-route-top=false]:not([data-route-list]{base}{sheet_ex}){{clip-path:polygon(0 0)!important;interactivity:inert!important}}{}",
            cover(&format!("[data-route-top=false]:not([data-route-list]{base}{sheet_ex})"))
        );
        if modal {
            style.push_str("[data-route-base]{visibility:visible!important}");
        }
        // The placeholder follows the visits in paint order. Clip the whole split
        // under a fullscreen page without changing its geometry or scroll offsets.
        if modal && can_open_fullscreen(plan) {
            style.push_str(":has(>[data-route-base=fullscreen])>:is([data-route-list],[data-route-base],[data-route-split-empty]){clip-path:polygon(0 0)!important}");
        }
        let resizable = has_resizable(plan);
        // A fold takes this name off the host. A media query cannot exclude the fold instead:
        // where a browser does not know the feature, `not (feature)` is false too.
        let unfolded = if embed {
            "exact-split"
        } else {
            "exact-unfolded"
        };
        let not_base = pick(modal, ":not([data-route-base])");
        for min_w in by_min.keys() {
            let list = format!(
                "[data-route-list][data-route-min=\"{min_w}\"][data-route-top=false]{not_base}{sheet_not}"
            );
            style.push_str(&format!(
                "@container {unfolded} (width<{min_w}px){{{list}{{{LIST_COVER}}}{}}}",
                cover(&list)
            ));
            // Keep the detail's box through a patch only while its columns fit.
            // Widening it mid-patch can clamp the scroll position of a child.
            if resizable {
                style.push_str(&format!(
                    "@container {unfolded} (min-width:{min_w}px){{[data-route-split-detail=\"{min_w}\"]{{\
position:absolute!important;box-sizing:border-box!important;min-inline-size:0!important;max-inline-size:none!important;\
inset-inline-start:var(--exact-detail-offset)!important;inset-inline-end:0!important;inline-size:auto!important}}}}"
                ));
            }
        }
        if !embed {
            style.push_str(&format!(
                "@media (horizontal-viewport-segments:2){{[data-route-col=\"0\"][data-route-split-fold-hide]{{{LIST_COVER}}}}}"
            ));
        }
        let names = pick(!embed, " exact-unfolded");
        style.push_str(&format!(
            "}}[data-route-top=false]{{visibility:hidden;pointer-events:none}}\
[data-route-split-empty]{{display:none}}\
{SPLIT_HOST}{{container:exact-split{names}/inline-size;min-inline-size:0}}"
        ));
        if resizable {
            // A tab's placeholder inherits the host offset. Its children and
            // the contents of each visit need none of the pane dimensions.
            style.push_str(
                "[data-exact-visit]>*,[data-route-split-empty]>*{--exact-col-offset:initial;--exact-col-width:initial;--exact-detail-offset:initial}\
[data-route-split-rail]{position:absolute;inset:0;pointer-events:none;z-index:2}\
[data-route-split-sep]{position:absolute;top:0;bottom:0;inline-size:8px;margin-inline-start:-4px;cursor:col-resize;pointer-events:auto;touch-action:none;user-select:none;-webkit-user-select:none}\
[data-route-split-sep]:focus-visible{outline:2px solid currentColor;outline-offset:-2px}",
            );
        }
        // Collect nested (col 0 -> col 1) split pairs for zero-CLS 3-pane cold SSR fallback.
        for (parent, child) in nested(plan) {
            let entry = &mut by_min.entry(threshold(child)).or_default().nested;
            let crowded = crowded((parent, child), |s| s.width);
            let tuple = (parent.width, threshold(parent), child.width, crowded);
            if !entry.contains(&tuple) {
                entry.push(tuple);
            }
        }
        let has_empty = (0..plan.nodes.len()).any(|site| is_placeholder(plan, site));
        let pane = format!("{container}position:absolute!important;box-sizing:border-box!important;min-inline-size:0!important;max-inline-size:none!important;");
        let placeholders = |top: &str| {
            if has_empty {
                (
                    format!(",{top}:has(~[data-route-split-empty])"),
                    format!(",{top}~[data-route-split-empty]"),
                )
            } else {
                Default::default()
            }
        };

        for (min_w, Layout { widths, nested }) in by_min {
            style.push_str(&format!("@container exact-split (min-width:{min_w}px){{"));
            for w in widths {
                let selector = format!("[data-route-list=\"{w}\"][data-route-min=\"{min_w}\"]");
                let list = format!("{selector}[data-route-top=false]");
                let detail = format!("{list}~{page}:not([data-route-modal])");
                // A list beside its placeholder outranks the preceding list's detail rule.
                let lists = if has_empty {
                    let last = format!("{selector}{page}:has(~[data-route-split-empty])");
                    format!("{list},{last},[data-route-list][data-route-top=false]~{last}")
                } else {
                    list
                };
                style.push_str(&format!(
                    "{lists}{{{pane}visibility:visible;pointer-events:auto;inset-inline-start:var(--exact-col-offset,0px)!important;inset-inline-end:auto!important;inline-size:var(--exact-col-width,{w}px)!important}}\
{detail}{{{pane}inset-inline-start:var(--exact-detail-offset,{w}px)!important;inset-inline-end:0!important;inline-size:auto!important}}"
                ));
                if has_empty {
                    style.push_str(&format!("{selector}{page}~[data-route-split-empty]{{{pane}display:block!important;inset-inline-start:var(--exact-detail-offset,{w}px)!important;inset-inline-end:0!important;inline-size:auto!important}}"));
                }
            }
            for (pw, pmin, cw, crowded) in nested {
                let p_sel = format!(
                    "[data-route-list=\"{pw}\"][data-route-min=\"{pmin}\"][data-route-col=\"0\"][data-route-top=false]"
                );
                let child = format!(
                    "[data-route-list=\"{cw}\"][data-route-min=\"{min_w}\"][data-route-col=\"1\"]"
                );
                let c_sel = format!("{child}[data-route-top=false]");
                let (last, empty) = placeholders(&format!("{p_sel}~{child}{page}"));
                let sum = pw.saturating_add(cw);
                let (width, offset) = if crowded {
                    // Leave the detail a point, as the runtime does.
                    let taken = pw + 1;
                    (
                        format!("min({cw}px,100% - {taken}px)"),
                        format!("min({sum}px,100% - 1px)"),
                    )
                } else {
                    (format!("{cw}px"), format!("{sum}px"))
                };
                style.push_str(&format!(
                        "{p_sel}~{c_sel}{last}{{inset-inline-start:var(--exact-col-offset,{pw}px)!important;inline-size:var(--exact-col-width,{width})!important;visibility:visible;pointer-events:auto}}\
{p_sel}~{c_sel}~{page}:not([data-route-modal]){empty}{{inset-inline-start:var(--exact-detail-offset,{offset})!important}}"
                    ));
            }
            style.push('}');
        }
        // Standalone builds only: dual-screen foldable viewport segments (`LLP 1212.002` D2).
        if !embed {
            let hide_rail = pick(resizable, "[data-route-split-rail]{display:none!important}");
            let (last, empty) = placeholders(&format!("[data-route-list]{page}"));
            let (last_rtl, empty_rtl) = placeholders(&format!(":dir(rtl) [data-route-list]{page}"));
            // A list beside its placeholder is no detail of the list before it.
            let list = pick(
                has_empty,
                ",[data-route-list]:has(~[data-route-split-empty])",
            );
            // A layer's important declarations win over the wider selectors of the width rules above.
            style.push_str(&format!(
                "@media (horizontal-viewport-segments:2){{{SPLIT_HOST}{{container-name:exact-split}}\
[data-route-list][data-route-top=false]{last}{{visibility:visible;pointer-events:auto}}\
@layer{{[data-route-list][data-route-top=false]{last}{{{container}position:absolute!important;box-sizing:border-box!important;inset-inline:auto!important;left:env(viewport-segment-left 0 0)!important;width:env(viewport-segment-width 0 0)!important}}\
[data-route-list][data-route-top=false]~{page}:not([data-route-modal]{list}){empty}{{{container}display:block!important;position:absolute!important;box-sizing:border-box!important;inset-inline:auto!important;left:env(viewport-segment-left 1 0)!important;width:env(viewport-segment-width 1 0)!important}}\
:dir(rtl) [data-route-list][data-route-top=false]{last_rtl}{{left:env(viewport-segment-left 1 0)!important;width:env(viewport-segment-width 1 0)!important}}\
:dir(rtl) [data-route-list][data-route-top=false]~{page}:not([data-route-modal]{list}){empty_rtl}{{left:env(viewport-segment-left 0 0)!important;width:env(viewport-segment-width 0 0)!important}}\
[data-route-col=\"0\"][data-route-split-fold-hide]{{visibility:hidden!important;pointer-events:none!important}}{hide_rail}}}}}"
            ));
        }
        return style;
    }
    // An explicitly visible child can paint and take focus inside a hidden ancestor.
    let covered = format!("[data-route-list][data-route-top=false]{sheet_not}");
    let width_ex = pick(bound(plan), "[data-route-width],");
    // A page that covers the window covers the list too.
    let opens_over = has_route_modal(plan) || has_presentation(plan);
    let beside = pick(opens_over, ":not([data-route-over])");
    let over = pick(
        opens_over,
        format!(
            "[data-route-over]{{{LIST_COVER}}}{}",
            cover("[data-route-over]")
        ),
    );
    let mut style = format!(
        "@layer{{[data-route-top]{{transition-behavior:normal!important}}\
[data-route-top=false]:not({width_ex}[data-route-list]{sheet_ex}){{clip-path:polygon(0 0)!important;interactivity:inert!important}}{}\
@media (width<{SPLIT_MINIMUM_PX}px){{{covered}{{{LIST_COVER}}}{}}}{over}}}\
[data-route-top=false]{{visibility:hidden}}",
        cover(&format!("[data-route-top=false]:not({width_ex}[data-route-list]{sheet_ex})")),
        cover(&covered),
    );
    let mut widths: Vec<_> = (0..plan.nodes.len())
        .filter_map(|site| width(plan, site))
        .collect();
    widths.sort_unstable_by(f64::total_cmp);
    widths.dedup();
    style.push_str(&format!("@media {}{{", min_query(plan)));
    for width in widths {
        let list = format!("[data-route-list=\"{width}\"][data-route-top=false]{beside}");
        let detail = format!("{list}~[data-route-top=true]:not([data-route-modal])");
        style.push_str(&format!(
            concat!(
                "{list},{detail}{{{container}position:absolute!important;box-sizing:border-box!important;",
                "min-inline-size:0!important;max-inline-size:none!important}}",
                "{list}{{visibility:visible;inset-inline-start:0!important;",
                "inset-inline-end:auto!important;inline-size:{width}px!important}}",
                "{detail}{{inset-inline-start:{width}px!important;",
                "inset-inline-end:0!important;inline-size:auto!important}}"
            ),
            container = container,
            list = list,
            detail = detail,
            width = width,
        ));
    }
    style.push('}');
    if bound(plan) {
        style.push_str(&format!(
            concat!(
                "[data-route-width]{beside}{{visibility:visible;position:absolute!important;box-sizing:border-box;inline-size:var(--route-width)!important;inset-inline-end:auto!important}}",
                "[data-route-width]{beside}~[data-route-top=true]:not([data-route-modal]){{position:absolute!important;inset-inline-start:var(--route-width)!important}}",
                "[data-route-split-empty]{{display:none!important}}",
                "[data-route-width][data-route-top=true]>[data-route-split-empty]{{display:flex!important;position:absolute!important;box-sizing:border-box;inset-block:0;inset-inline-start:100%;inline-size:calc(100vw - var(--route-width))}}"
            ),
            beside = beside,
        ));
    }
    style
}

pub(crate) struct RouteTab<'a> {
    selected: bool,
    pub router: &'a Value,
    pub name: &'a Value,
    pub index: usize,
    pub stack: &'a Items,
}

pub(crate) fn selected_tab<'a>(plan: &Plan, runner: &'a DevStyleSnapshot) -> Option<RouteTab<'a>> {
    tabs(plan, runner)?.find(|tab| tab.selected)
}

fn tabs<'a>(
    plan: &Plan,
    runner: &'a DevStyleSnapshot,
) -> Option<impl Iterator<Item = RouteTab<'a>>> {
    let slot = plan.slot(plan.router?);
    let router = runner.slot(plan.str(slot.name))?;
    let Value::Record(fields) = router else {
        return None;
    };
    let [tab, Value::List(tabs), ..] = &fields[..] else {
        return None;
    };
    Some(tabs.iter().enumerate().filter_map(move |(index, value)| {
        let Value::Record(row) = value else {
            return None;
        };
        let [name, Value::List(stack)] = &row[..] else {
            return None;
        };
        Some(RouteTab {
            selected: name == tab,
            router,
            name,
            index,
            stack,
        })
    }))
}

pub(crate) fn selected_stack<'a>(plan: &Plan, runner: &'a DevStyleSnapshot) -> Option<&'a Items> {
    Some(selected_tab(plan, runner)?.stack)
}

fn visit_key(value: &Value) -> Option<String> {
    let Value::Record(visit) = value else {
        return None;
    };
    let Value::Number(id) = visit.first()? else {
        return None;
    };
    Some(id.to_string())
}

fn visit_route_name(value: &Value) -> Option<&str> {
    let Value::Record(visit) = value else {
        return None;
    };
    visit.get(1)?.as_str()
}

/// A visit's place among the columns of `plan.route_splits` before scripts run (`LLP 1212.002` D2).
struct ColdColumn<'a> {
    /// The split of a list.
    list: Option<&'a RouteSplitsRow>,
    index: usize,
    fold_hide: bool,
    /// The last page before the first modal.
    base: Option<ColdModal>,
}

/// A modal, and any page above it, is in no column.
fn cold_column<'a>(
    plan: &'a Plan,
    runner: &DevStyleSnapshot,
    key: &str,
    embed: bool,
    collapsed: &[String],
    empty: bool,
    modal: Option<ColdModal>,
) -> Option<ColdColumn<'a>> {
    let stack = selected_stack(plan, runner)?;
    let count = modal.map_or(stack.len(), |m| m.index);
    let split_for = |r_idx: usize| {
        plan.route_splits
            .iter()
            .find(|s| s.route.0 as usize == r_idx)
            // Opening a compact snapshot with CSS alone can show its list twice.
            // Activation changes the primary content and the pane attributes together.
            .filter(|s| {
                !plan.resources.iter().any(|row| {
                    read_route(plan, row) == Some(s.route)
                        && matches!(runner.resource(plan.str(row.name)), Some(Value::Record(fields))
                        if fields.first() == Some(&Value::Bool(true)))
                })
            })
    };
    // A pane that hides its column opens none beside it.
    let hidden = |visit: &str| collapsed.iter().any(|key| key == visit);
    let route_idx = |name: &str| plan.routes.iter().position(|r| plan.str(r.name) == name);
    let mut column = 0;
    let mut previous = None;
    let mut below_hidden = false;
    let mut found = None;
    for (i, entry) in stack.iter().take(count).enumerate() {
        let route = visit_route_name(entry).and_then(route_idx);
        if let Some(index) = route {
            if column < 2
                && previous.is_some_and(|prev| {
                    !below_hidden
                        && split_for(prev).is_some()
                        && super::declared_ancestors(plan, index).any(|i| i == prev)
                })
            {
                column += 1;
            }
            below_hidden = visit_key(entry).is_some_and(|visit| hidden(&visit));
            previous = route;
        }
        if let Some((_, selected, pane)) = &mut found {
            if *selected == column {
                *pane = None;
            }
        } else if visit_key(entry).as_deref() == Some(key) {
            found = Some((i + 1 == count, column, route));
        }
    }
    let (last, index, route) = found?;
    let base = modal.filter(|_| last);
    // A base is a list only beside its placeholder.
    let route = route.filter(|_| !hidden(key) && (base.is_none() || empty && index < 2));
    let list = route.and_then(split_for);
    // A list on top shows its placeholder in the next column.
    let beside = empty && !below_hidden && previous.and_then(split_for).is_some();
    let columns = column + usize::from(beside);
    Some(ColdColumn {
        list,
        index,
        fold_hide: !embed && !last && list.is_some() && index == 0 && columns >= 2,
        base,
    })
}

/// The visits beside `node` whose panes hide their column.
pub(crate) fn cold_collapsed(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
) -> Vec<String> {
    let parent = node.parent.and_then(|id| runner.view_node(id));
    (parent.iter().flat_map(|parent| parent.child_nodes()))
        .filter(|pane| pane.props.str(PropId::NavigationSplit) == Some(COLLAPSED))
        .filter_map(|pane| cold_pane_key(plan, runner, &pane))
        .collect()
}

/// Whether an `empty=` pane is beside `node`.
pub(crate) fn cold_empty(runner: &DevStyleSnapshot, node: &SsrNode) -> bool {
    let parent = node.parent.and_then(|id| runner.view_node(id));
    (parent.iter().flat_map(|parent| parent.child_nodes()))
        .any(|pane| pane.props.str(PropId::NavigationSplit) == Some("placeholder"))
}

/// A covered list can still paint beside its detail at the wide breakpoint.
pub(crate) fn append_cold_split_attrs(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    key: Option<&str>,
    embed: bool,
    covered: bool,
    list: Option<f64>,
    collapsed: &[String],
    empty: bool,
    modal: Option<ColdModal>,
    over: bool,
    attrs: &mut String,
) -> bool {
    use std::fmt::Write;
    let column = key
        .filter(|_| !plan.route_splits.is_empty())
        .and_then(|key| {
            let _ = write!(
                attrs,
                r#" data-exact-visit="{}""#,
                crate::projection::escape(key)
            );
            cold_column(plan, runner, key, embed, collapsed, empty, modal)
        });
    let _ = write!(attrs, " data-route-top=\"{}\"", !covered);
    if let Some(column) = column {
        if let Some(split) = column.list {
            let (w, min_w) = (split.width, threshold(split));
            let _ = write!(attrs, " data-route-list=\"{w}\" data-route-min=\"{min_w}\"");
        }
        let _ = write!(attrs, " data-route-col=\"{}\"", column.index);
        attrs.push_if(column.fold_hide, " data-route-split-fold-hide=\"\"");
        if let Some(base) = column.base {
            let kind = pick(base.fullscreen, "fullscreen");
            let _ = write!(attrs, r#" data-route-base="{kind}""#);
        }
        return column.list.is_some();
    }
    if let Some(width) = list {
        let _ = write!(attrs, " data-route-list=\"{width}\"");
        attrs.push_if(over, " data-route-over=\"\"");
    }
    list.is_some() && !over
}

pub(crate) fn cold_root(plan: &Plan, runner: &DevStyleSnapshot) -> Option<String> {
    visit_key(selected_stack(plan, runner)?.first()?)
}

/// The views that a page shows as it opens, the lists beside a split's detail page included.
pub(crate) fn visible_views(plan: &Plan, page: &DevStyleSnapshot) -> Vec<SsrViewId> {
    if !plan.route_splits.is_empty() {
        return page.visible_views(|id, _| cold_list(plan, page, id).is_some());
    }
    let list = selected(plan).then(|| cold_root(plan, page)).flatten();
    page.visible_views(|id, props| {
        list.as_deref().is_some_and(|key| {
            props.str(PropId::NavigationKey) == Some(key)
                && (page.view_site(id)).is_some_and(|site| width(plan, site.0 as usize).is_some())
        })
    })
}

/// The declared split whose list the pane `id` shows in a column. Under a modal a list is inert.
fn cold_list<'a>(
    plan: &'a Plan,
    page: &DevStyleSnapshot,
    id: SsrViewId,
) -> Option<&'a RouteSplitsRow> {
    let (node, site) = (page.view_node(id)?, page.view_site(id)?);
    let visit = cold_visit_key(plan, page, &node, site);
    let own = || node.props.str(PropId::NavigationKey);
    let key = (visit.as_ref().and_then(|visit| visit.as_str()))
        .or_else(|| own().filter(|_| pane(plan, site.0 as usize)))?;
    let empty = cold_empty(page, &node);
    if cold_top(plan, page, key) && !empty || cold_modal(plan, &node, page).is_some() {
        return None;
    }
    let collapsed = cold_collapsed(plan, page, &node);
    cold_column(plan, page, key, false, &collapsed, empty, None)?.list
}

/// Why the columns of this page need a script: a list has a divider or a pane a width of its own.
pub(crate) fn scripted_width(plan: &Plan, page: &DevStyleSnapshot) -> Option<Reason> {
    if !bound(plan) && plan.route_splits.is_empty() {
        return None;
    }
    // The cold page leaves out a computed width on a stack without a declared split.
    let stack = selected_stack(plan, page)
        .into_iter()
        .flat_map(|stack| stack.iter());
    let stack: Vec<_> = stack.filter_map(visit_key).collect();
    let elsewhere = |step| match step {
        SsrOccurrence::Row(region, Value::Number(visit), _) => {
            crate::route_scroll::entries(plan, region, false).is_some()
                && !stack.contains(&visit.to_string())
        }
        _ => false,
    };
    let computed = |id| {
        (page.view_site(id)).is_some_and(|site| bound_width(plan, site.0 as usize))
            && !page.view_occurrences(id).any(elsewhere)
    };
    let scripted = |&id: &SsrViewId| {
        let list = cold_list(plan, page, id);
        if list.is_some_and(|split| split.max_pane > split.min_pane) {
            return true;
        }
        let asked = || {
            let props = page.view_node(id)?.props;
            let width = props.str(PropId::NavigationSplit)?.trim().parse::<f64>();
            width.ok().filter(|w| *w > 0. && w.is_finite())
        };
        (list.is_some() || computed(id)) && asked().is_some()
    };
    page.visible_views(|id, _| computed(id) || cold_list(plan, page, id).is_some())
        .iter()
        .any(scripted)
        .then_some(Reason::Unproved {
            why: "split column width",
        })
}

/// What the pages beside `node` ask for in place of their declared presentation, by visit.
fn cold_modes<'a>(
    plan: &Plan,
    node: &SsrNode<'_>,
    runner: &'a DevStyleSnapshot,
) -> std::collections::HashMap<String, &'a str> {
    let parent = node.parent.and_then(|id| runner.view_node(id));
    (parent.into_iter())
        .flat_map(|parent| parent.child_nodes())
        .filter_map(|pane| {
            let mode = pane.props.str(PropId::NavigationPresentation)?;
            Some((cold_pane_key(plan, runner, &pane)?, mode))
        })
        .collect()
}

/// Whether a page covers the list below it, as in `routeSplitCommit`: one opens as a modal and is
/// no sheet that leaves the list in view.
pub(crate) fn cold_over(plan: &Plan, node: &SsrNode<'_>, runner: &DevStyleSnapshot) -> bool {
    let modes = cold_modes(plan, node, runner);
    selected_stack(plan, runner).is_some_and(|stack| {
        (stack.iter().skip(1)).any(|visit| {
            !matches!(cold_mode(&modes, visit), Some("modal" | "sheet"))
                && cold_kind(plan, visit, &modes).is_some()
        })
    })
}

/// What the page of a visit asks for, among `modes`.
fn cold_mode<'a>(
    modes: &std::collections::HashMap<String, &'a str>,
    visit: &Value,
) -> Option<&'a str> {
    modes.get(&visit_key(visit)?).copied()
}

/// The document does not know whether a compact sheet opens as a page.
fn cold_kind(
    plan: &Plan,
    visit: &Value,
    modes: &std::collections::HashMap<String, &str>,
) -> Option<RoutePresentation> {
    use RoutePresentation::{FullScreen, Sheet};
    match cold_mode(modes, visit) {
        Some("push") => None,
        Some("modal" | "sheet") => Some(Sheet),
        Some("fullscreen") => Some(FullScreen),
        _ => plan
            .routes
            .iter()
            .find(|route| Some(plan.str(route.name)) == visit_route_name(visit))
            .map(|route| route.presentation)
            .filter(|kind| matches!(kind, Sheet | FullScreen)),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ColdModal {
    index: usize,
    fullscreen: bool,
}

/// Where the stack's first modal is. As in `routeSplitModal`, the root is none.
pub(crate) fn cold_modal(
    plan: &Plan,
    node: &SsrNode<'_>,
    runner: &DevStyleSnapshot,
) -> Option<ColdModal> {
    let modes = cold_modes(plan, node, runner);
    let stack = selected_stack(plan, runner)?;
    let mut first = None;
    for (index, visit) in stack.iter().enumerate().skip(1) {
        if let Some(kind) = cold_kind(plan, visit, &modes) {
            let modal = first.get_or_insert(ColdModal {
                index,
                fullscreen: false,
            });
            if kind == RoutePresentation::FullScreen {
                modal.fullscreen = true;
                break;
            }
        }
    }
    first
}

pub(crate) fn stack_root(node: &SsrNode<'_>, runner: &DevStyleSnapshot) -> bool {
    node.props
        .str(PropId::NavigationKey)
        .and_then(|key| key.parse().ok())
        .is_some_and(|id| {
            runner.visit_location(id).is_some() && runner.location_beneath(id).is_none()
        })
}

pub(crate) fn runtime_for(
    plan: &Plan,
    development: bool,
    controls: bool,
    embed: bool,
    app_id: Option<&str>,
    windows: crate::list_window::Selection,
) -> String {
    if !selected(plan) {
        return String::new();
    }
    let decl_split = !plan.route_splits.is_empty();
    let resizable = decl_split && has_resizable(plan);
    let fold_enabled = decl_split && !embed;
    let compact = decl_split && compact_presenter(plan);
    let mut js = format!("const routeSplitMedia=matchMedia('{}');", min_query(plan));
    if decl_split {
        let mut splits = serde_json::Map::new();
        for s in &plan.route_splits {
            if let Some(row) = plan.routes.get(s.route.0 as usize) {
                let entry = if resizable {
                    serde_json::json!([s.width, threshold(s), s.min_pane, s.max_pane])
                } else {
                    serde_json::json!([s.width, threshold(s)])
                };
                splits.insert(plan.str(row.name).to_owned(), entry);
            }
        }
        js.push_str(&format!(
            "const routeSplits={}",
            serde_json::Value::Object(splits)
        ));
        js.push_if(
            fold_enabled,
            ",routeFoldMedia=matchMedia('(horizontal-viewport-segments:2)')",
        );
        if resizable {
            js.push_str(&format!(
                ",routeSplitKeyPrefix='exact:pane:{}:'",
                storage::app_key(plan, app_id)
            ));
        }
        js.push(';');
    }
    let pane_modal = has_route_modal(plan);
    let has_modal = pane_modal || has_presentation(plan);
    let empty_inert = decl_split
        && has_modal
        && (0..plan.nodes.len())
            .any(|site| is_placeholder(plan, site) && props::has_prop(plan, site, PropId::Inert));
    // `routeSplitAskedModes` reads what each mounted page asks for in place of its declared
    // presentation. `routeSplitUnder` tells whether a visit shows below a modal. Only the commit
    // tells what a page that opens asks for, so with `split-late` the page below one that can ask counts.
    // A page covers the list if its route or itself makes it a modal and it asks for no sheet: it is
    // then drawn as a whole page (`split-over`).
    js.push_str(&crate::output::split_input_js(plan));
    // Tabs keep their visits mounted. The split's host is the parent of the current stack's first
    // one, and `split-tabs` releases the lists of the other stacks.
    // `routeSplitColumns` counts columns as `exact_route::project_stacks_with_presentation_requests`
    // does. As in `active_split_layout`, a list can grow until the one after it has its minimum, which
    // `others` keeps for the separators. Two visits to one route have a separator each.
    // Each stays with its visit, so it keeps focus and a drag when the other closes. A visit that
    // replaces its owner takes it over.
    let asks = any_asks(plan);
    let field = composition(plan);
    let covered = super::covered::enabled(plan);
    if field {
        let excluded = crate::grouped::live_exclusion(plan);
        js.push_str(&format!("const routeSplitExcluded={excluded};"));
    }
    let mut source =
        include_str!("route-split.js").replace("/*list.preview*/", crate::list_window::PREVIEW);
    // A marker MUST expand before one that encloses it: `split-resize`, then `split-fit`, then `split-decl`.
    for (choice, selected) in [
        // The mounted panes still hold the old requests until the push paints.
        ("field-panes", field && (asks || pane_modal)),
        ("field-modal", field && pane_modal),
        // A retained range adds comment boundaries but no element to the focus path.
        ("field-ranges", field && crate::viewport_list::enabled(plan)),
        // A windowed list puts a rail and a slot around each row, and can leave a row unbuilt.
        ("field-windows", field && windows.enabled()),
        ("scoped", crate::bindings::scoped(plan)),
        ("lazy", windows.lazy),
        ("field-lazy", field && windows.lazy),
        // Panes that ask for a width, or 0 to hide their column. A patch keeps the old content of
        // a column it finds hidden, so showing one takes another turn.
        ("split-asks", asks),
        ("leaving", plan.facts.leaving.get().any),
        // A field named style shadows its form's CSS declaration.
        (
            "split-form",
            decl_split
                && plan
                    .view_nodes()
                    .any(|(_, node)| crate::active::events::form(plan, &node)),
        ),
        (
            "split-fullscreen",
            decl_split && has_modal && can_open_fullscreen(plan),
        ),
        ("split-overlay", has_modal),
        ("split-late", asks_overlay(plan)),
        ("split-under", decl_split && has_modal && watched(plan)),
        ("split-over", has_modal && !decl_split),
        ("compact-embed", compact && embed),
        ("split-compact", compact),
        ("split-tabs", super::tab_contexts(plan)),
        // `Number` reads `0x10`, `0o10` and `0b10`. Rust, and so the engine, does not.
        ("split-width", asks || bound(plan)),
        ("split-bound", bound(plan)),
        ("split-fold", fold_enabled),
        ("split-reader", plan.reads_split()),
        ("split-editor", editor(plan)),
        ("split-field", field),
        ("split-covered", covered),
        ("split-columns", plan.reads_split() || field || covered),
        ("split-watch", watched(plan)),
        ("split-listen-fold", fold_enabled),
        ("split-resize", resizable),
        ("split-fit", asks || overflows(plan)),
        ("split-decl", decl_split),
        ("split-modal", has_modal),
        ("split-scopes", crate::bindings::scoped(plan)),
        ("empty-inert", empty_inert),
        (
            "split-inert",
            empty_inert || crate::output::covered_inert(plan),
        ),
        ("split-embed", embed),
        ("split-control", controls),
        ("split-position", crate::route_scroll::places(plan)),
        ("split-reading", development),
    ] {
        source = super::select_template(&source, choice, selected);
    }
    let asks = asks_on_top(plan, false).unwrap_or_default();
    js.push_script(&source.replace("$asksOnTop", &asks));
    js
}
