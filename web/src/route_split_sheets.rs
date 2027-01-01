//! The sheets that routes declare: their stops, their runtime and their styles.
use super::{
    asks_on_top, asks_overlay, compact_sheet, compact_sheets, declared_sheets, has_route_modal,
    owns_modal_presentation, pane, selected, top_only,
};
use crate::{control_emission::pick, plan::Plan, projection::props};
use exact_core_engine::{DevStyleSnapshot, SsrNode, SsrViewId};
use exact_kernel_style::PropId;

pub(super) fn modal_pane(plan: &Plan, site: usize, node: &SsrNode<'_>) -> bool {
    node.props
        .str(PropId::NavigationPresentation)
        .is_some_and(super::modal_value)
        && owns_modal_presentation(plan, site)
}

/// A link needs the presenting visit even when no action writes the router.
pub(crate) fn modal_session(plan: &Plan) -> bool {
    super::asks_modal(plan) || declared_sheets(plan) && crate::routes::has_href(plan)
}

/// A new document cannot present a sheet over the page that opened it. A pane
/// can choose its presentation at run time, so keep its incoming links too.
pub(crate) fn modal_input(plan: &Plan, page: &DevStyleSnapshot, visible: &[SsrViewId]) -> bool {
    let panes = super::asks_modal(plan);
    if !panes && !declared_sheets(plan) {
        return false;
    }
    visible.iter().any(|&id| {
        let Some(node) = page.view_node(id) else {
            return false;
        };
        if panes
            && page
                .view_site(id)
                .is_some_and(|site| modal_pane(plan, site.0 as usize, &node))
        {
            return true;
        }
        let Some(url) = crate::native_route::local_link(plan, &node) else {
            return false;
        };
        let Some(route) = plan.route_pattern(url) else {
            return true;
        };
        let name = plan.str(plan.routes[route].name);
        plan.facts.route_options.sheets.contains(name)
            || super::presentations(plan).any(|(site, code)| {
                crate::regions::may_present(plan, site, code, name, super::modal_value)
            })
    })
}

/// A cold region handles modal panes itself. Declared sheets wait for the route session.
/// The compiler gives a root without a Back control an empty name.
pub(crate) fn names_back(plan: &Plan) -> bool {
    (declared_sheets(plan) && plan.facts.cold_region.is_none() || has_route_modal(plan))
        && plan.nodes.iter().any(|node| {
            crate::plan::first_prop(plan, &node, PropId::NavigationBack)
                .is_some_and(|b| super::literal_value(plan, b.expr) != Some(""))
        })
}

/// How a session gets the view that Back opens.
#[derive(Clone, Copy)]
pub(crate) enum BackLoads {
    /// The script has every view.
    Nothing,
    /// A view, and the router too if `router` says that it comes with the first navigation.
    Region { router: bool },
}

const ROUTE_BACK: &str = "function routeBack(go){go();}";

/// The choices come innermost first.
fn region_back(choices: &[(&str, bool)]) -> String {
    let mut source = include_str!("region-back.js").to_owned();
    for &(choice, on) in choices {
        source = crate::routes::select_template(&source, choice, on);
    }
    crate::events::compact_script(&source)
}

const BACK_PRESS: &str = include_str!("route-back.js");

/// The route session handles Escape once it replaces the cold region.
pub(crate) fn back_script(plan: &Plan, loads: BackLoads) -> String {
    if plan.facts.cold_region.is_some() {
        return String::new();
    }
    let named = names_back(plan);
    let press = if named {
        crate::events::compact_script(BACK_PRESS)
    } else {
        String::new()
    };
    let modal = pick(crate::events::modal_keys(plan), "||e._keyModal");
    let pane = "const page=r.querySelector('[data-route-modal]:not([inert])')";
    let layer = "r.querySelector('dialog:modal,:popover-open')";
    let listens = has_route_modal(plan);
    if !listens && !declared_sheets(plan) {
        return press;
    }
    let go = match loads {
        BackLoads::Nothing => ROUTE_BACK.into(),
        BackLoads::Region { router } => {
            region_back(&[("router", router), ("literal", false), ("tx", true)])
        }
    };
    if !listens {
        return press + &go;
    }
    let back = "turn(()=>{nav=routeMove('back',nav);})";
    let back = match plan.facts.route_options.slide {
        true => format!("routeSlide(()=>{back})"),
        false => back.into(),
    };
    let unless = pick(named, "if(!routeBackPress(page))");
    // A page that held the key while it loaded calls `routeEscape` without an event.
    format!("{press}{go}function routeEscape(e){{if(e&&(e.key!=='Escape'||e.defaultPrevented{modal})||{layer})return;{pane};if(page){{e?.preventDefault();{unless}routeBack(()=>{back});}}}}addEventListener('keydown',routeEscape);")
}

/// The `routeBack` of a continuation, in place of the one in `script`.
pub(crate) fn continued_back(
    plan: &Plan,
    literal: bool,
    script: &str,
) -> Option<(usize, &'static str, String)> {
    let at = script.find(ROUTE_BACK)?;
    let mut source = region_back(&[("router", false), ("literal", literal), ("tx", false)]);
    // The first script of the page holds an Escape for this session.
    source.push_str(pick(
        has_route_modal(plan),
        "regionState.escape=routeEscape;",
    ));
    Some((at, ROUTE_BACK, source))
}

/// Both scalar and dynamic regions can press a local control before the router loads.
pub(crate) fn cold_escape(plan: &Plan) -> String {
    let shown = super::presentations(plan).any(|(site, _)| {
        crate::regions::emitted_node(plan, &plan.node(exact_plan::NodesId(site as u32)))
    });
    if !shown {
        return String::new();
    }
    let named = names_back(plan);
    let source = crate::routes::select_template(include_str!("region-escape.js"), "back", named);
    crate::events::compact_script(pick(named, BACK_PRESS)) + &crate::events::compact_script(&source)
}

/// Whether the runtime of declared sheets can present this page. A page that computes its
/// presentation presents itself.
pub(crate) fn presents_declared(plan: &Plan, site: usize) -> bool {
    declared_sheets(plan)
        && (!owns_modal_presentation(plan, site)
            || props::direct(plan, site, PropId::NavigationPresentation) == Some("modal"))
}

fn limited_routes<'p>(plan: &'p Plan<'p>, site: usize) -> Vec<&'p exact_plan::RoutesRow> {
    if !presents_declared(plan, site) || !props::has_prop(plan, site, PropId::NavigationDetent) {
        return Vec::new();
    }
    let node = plan.node(exact_plan::NodesId(site as u32));
    exact_core_plan::native_tables::limited_routes(plan, &node)
}

/// Whether the sheet's runtime takes the page's list of stops.
pub(crate) fn limits_stops(plan: &Plan, site: usize) -> bool {
    !limited_routes(plan, site).is_empty()
}

/// Whether the element carries the page's list. The attribute turns the page of a direct visit into
/// a card, so a page leaves it out when its declared sheets are the only use of the list.
pub(crate) fn owns_stops(plan: &Plan, site: usize) -> bool {
    let sheets = &plan.facts.route_options.sheets;
    let routes = limited_routes(plan, site);
    props::has_prop(plan, site, PropId::NavigationDetent)
        && (routes.is_empty() || routes.iter().any(|r| !sheets.contains(plan.str(r.name))))
}

pub(crate) fn has_sheet_preferences(plan: &Plan) -> bool {
    !plan.route_form_widths.is_empty() || !plan.route_sheet_placements.is_empty()
}

// The sheet stylesheet applies to siblings too. Keep a fitted first stop
// independent of whether that route requests a width.
pub(super) fn sheet_rows<'a>(
    plan: &'a Plan<'a>,
    site: usize,
) -> impl Iterator<Item = (&'a str, f64, bool, Option<&'a str>)> {
    let mut sizes = plan.route_form_widths.iter().peekable();
    let infer = !owns_stops(plan, site);
    plan.routes
        .iter()
        .enumerate()
        .filter_map(move |(i, route)| {
            let width = sizes
                .next_if(|s| s.route.0 as usize == i)
                .map_or(0., |s| s.width);
            let fit = infer && plan.sheet_stops(route).next() == Some("fit-content");
            let placement = plan.sheet_placement(i);
            (width > 0. || fit || placement.is_some())
                .then(|| (plan.str(route.name), width, fit, placement))
        })
}

pub(crate) fn sheet_notes(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &std::path::Path,
) -> Vec<exact_diag::Diagnostic> {
    if !declared_sheets(plan) {
        return Vec::new();
    }
    let callers = std::cell::LazyCell::new(|| crate::routes::kept::callers(plan));
    let mut notes = Vec::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        let literal = |id| props::direct(plan, site, id);
        let mode = literal(PropId::NavigationPresentation) == Some("modal");
        let stops = literal(PropId::NavigationDetent);
        if !(mode || stops.is_some()) || !pane(plan, site) {
            continue;
        }
        let Some((_, routes)) = node
            .arm
            .and_then(|arm| crate::routes::kept::arm_frame(plan, arm, &callers))
        else {
            continue;
        };
        let &[name] = routes.as_slice() else { continue };
        if !plan.facts.route_options.sheets.contains(name) {
            continue;
        }
        // A page that asks for a modal is one in a wide window too.
        let compact = |r: &exact_plan::RoutesRow| compact_sheet(r) && plan.str(r.name) == name;
        let mode = mode && !plan.routes.iter().any(|r| compact(&r));
        let same = stops.is_some_and(|value| {
            plan.routes.iter().any(|r| {
                plan.str(r.name) == name && value.split_ascii_whitespace().eq(plan.sheet_stops(r))
            })
        });
        let remove = match (mode, same) {
            (true, true) => "`navigationPresentation` and `navigationDetent`",
            (true, false) => "`navigationPresentation`",
            (false, true) => "`navigationDetent`",
            _ => continue,
        };
        let mut note = exact_diag::Diagnostic::new(
            crate::diagnostic::REPEATED_SHEET,
            format!("The `{name}` route already declares this sheet. Remove {remove} from its outer element."),
        );
        note.doc = "docs/site/pages/navigation.md#sheets".into();
        note.range = crate::provenance::range(map, site, app).ok();
        notes.push(note);
    }
    notes
}

fn limit_template(plan: &Plan, source: &str) -> String {
    let limit = (0..plan.nodes.len()).any(|site| limits_stops(plan, site));
    crate::routes::select_template(source, "limit", limit)
}

fn sheet_template(plan: &Plan, source: &str) -> String {
    let resize = plan.routes.iter().any(|r| {
        plan.facts.route_options.sheets.contains(plan.str(r.name))
            && plan.sheet_stops(r).nth(1).is_some()
    });
    // `showModal()` moves the focus to the first control. A command can have focused another one.
    // So can the person have, in a page that the width makes a sheet.
    let claims = crate::commands::selected(plan).claims_focus || compact_sheets(plan);
    let source = crate::routes::select_template(
        source,
        "placement",
        !plan.route_sheet_placements.is_empty(),
    );
    let split = !plan.route_splits.is_empty();
    let source = crate::routes::select_template(&source, "compact-split", split);
    let source = crate::routes::select_template(&source, "compact", compact_sheets(plan));
    let source = limit_template(plan, &source);
    let source =
        crate::routes::select_template(&source, "sheet-scroll", crate::route_scroll::places(plan));
    let stacked = super::stacked_sheets(plan);
    let source = crate::routes::select_template(&source, "stacked", stacked);
    let source = crate::routes::select_template(&source, "focus-claim", claims);
    let source = crate::routes::select_template(&source, "back", names_back(plan));
    let source = crate::routes::select_template(&source, "asks", asks_overlay(plan));
    let under = !split && !top_only(plan);
    let under = under && (plan.facts.binding_graph.get() || selected(plan));
    let source = crate::routes::select_template(&source, "under", under);
    let fades = plan.facts.route_options.page_fade;
    let source = crate::routes::select_template(&source, "page-fade", fades);
    crate::routes::select_template(&source, "resize", resize)
}

/// The specs of the declared sheets and their script. `routeSheetSpec` gives none for a visit that
/// the browser draws as a whole page.
pub(crate) fn sheet_runtime(plan: &Plan) -> String {
    let mut sizes = plan.route_form_widths.iter().peekable();
    let sheets: serde_json::Map<_, _> = plan
        .routes
        .iter()
        .enumerate()
        .filter_map(|(i, route)| {
            let width = sizes
                .next_if(|row| row.route.0 as usize == i)
                .map(|row| row.width);
            let name = plan.str(route.name);
            if !plan.facts.route_options.sheets.contains(name) {
                return None;
            }
            let stops: Vec<_> = plan.sheet_stops(route).collect();
            // Prefix names so a route cannot match an inherited property.
            let mut spec = serde_json::json!([stops, width]);
            let word = plan.sheet_placement(i);
            let compact = compact_sheet(&route);
            let spec_row = spec.as_array_mut().unwrap();
            if word.is_some() || compact {
                spec_row.push(word.into());
            }
            if compact {
                spec_row.push(1.into());
            }
            Some((format!("${name}"), spec))
        })
        .collect();
    let specs =
        crate::sanitize::escape_inline_script(&serde_json::Value::Object(sheets).to_string());
    let submit = plan
        .nodes
        .iter()
        .enumerate()
        .any(|(site, node)| crate::events::form(plan, &node) && pane(plan, site));
    // A marker MUST expand before one that encloses it.
    let runtime = crate::routes::select_template(include_str!("route-sheet.js"), "submit", submit);
    let asks = asks_on_top(plan, false).unwrap_or_default();
    // On reload a presenter can render before the sheet that asks to cover it.
    let initial = if asks.is_empty() {
        "false".into()
    } else {
        asks.replace("routeTop()", "stack[i]")
    };
    let runtime = sheet_template(plan, &runtime)
        .replace("$asksOnTop", &asks)
        .replace("$asksAt", &initial);
    format!("const routeSheets={specs};{runtime}")
}

const MODAL: &str = "[navigationpresentation=modal]";

pub(crate) fn sheet_selector(plan: &Plan) -> Option<&'static str> {
    plan.router?;
    if (0..plan.nodes.len()).any(|site| pane(plan, site) && owns_stops(plan, site))
        || declared_sheets(plan) && !has_route_modal(plan)
    {
        Some(MODAL)
    } else {
        // A preference on one route must not turn unrelated modal pages into cards.
        match (declared_sheets(plan), !plan.route_sheet_placements.is_empty()) {
            (true, true) => Some("[navigationpresentation=modal]:where([data-route-sheet],[data-sheet-width],[data-sheet-placement],[navigationdetent])"),
            (true, false) => Some("[navigationpresentation=modal]:where([data-route-sheet],[data-sheet-width],[navigationdetent])"),
            (false, true) => Some("[navigationpresentation=modal]:where([data-sheet-width],[data-sheet-placement],[navigationdetent])"),
            (false, false) => has_sheet_preferences(plan).then_some("[navigationpresentation=modal]:where([data-sheet-width],[navigationdetent])"),
        }
    }
}

/// The heights of the stops that a route gives in points or as a share of the window.
fn stop_heights(plan: &Plan) -> String {
    let rules: std::collections::BTreeSet<_> = plan
        .routes
        .iter()
        .filter(|route| plan.facts.route_options.sheets.contains(plan.str(route.name)))
        .flat_map(|route| plan.sheet_stops(&route).map(str::to_owned).collect::<Vec<_>>())
        .filter_map(|stop| {
            let (number, unit) = match stop.strip_suffix('%') {
                Some(share) => (share, "dvh"),
                None => (&*stop, "px"),
            };
            let height: f64 = number.parse().ok()?;
            Some(format!(
                r#"[data-route-sheet]{MODAL}[navigationdetent="{stop}"]{{height:{height}{unit}!important}}"#
            ))
        })
        .collect();
    if rules.is_empty() {
        return String::new();
    }
    let rules = Vec::from_iter(rules).concat();
    format!("@media (width < 840px){{{rules}}}\n")
}

/// The rules in `:where()` give way to the styles of the page, which are an attribute or, when
/// several elements share them, a class.
pub(crate) fn sheet_style(plan: &Plan, selector: &str) -> String {
    use std::fmt::Write;
    let css = crate::routes::select_template(
        include_str!("route-sheet.css"),
        "dialog",
        declared_sheets(plan),
    );
    // Declared sheets are dialogs with their own backdrop.
    let css = crate::routes::select_template(&css, "pane", has_route_modal(plan));
    let placed = !plan.route_sheet_placements.is_empty();
    let css = crate::routes::select_template(&css, "placement", placed);
    let css = limit_template(plan, &css);
    let mut out = css.replace(MODAL, selector);
    if super::stacked_sheets(plan) {
        out.push_str(
            "[data-route-top=false]:has(+dialog[data-route-sheet]:modal){visibility:visible}",
        );
    }
    if declared_sheets(plan) {
        out.push_str(&sheet_template(plan, include_str!("route-dialog.css")));
        out.push_str(&stop_heights(plan));
    }
    if plan.route_form_widths.is_empty() {
        return out.replace("var(--sheet-width,35rem)", "35rem");
    }
    let mut seen = std::collections::BTreeSet::new();
    for size in &plan.route_form_widths {
        let width = size.width;
        if !seen.insert(width.to_bits()) {
            continue;
        }
        let _ = writeln!(
            out,
            r#"[data-sheet-width="{width}"]{{--sheet-width:{width}px}}"#
        );
    }
    out
}
