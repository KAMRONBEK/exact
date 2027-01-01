//! `scroll document`: the box is the page's own scroll (LLP 1172.011.001).
//! Style puts its content in the document's flow, so the window scrolls it. The session only
//! reads which box is the page.
use crate::census::Census;
use crate::control_emission::{choose, optional, pick, select_template};
use crate::mode::{ancestry, dom_parent, parent};
use crate::plan::{bindings, first_prop, first_style, scalar_literal, Plan};
use crate::projection::{nodes::plan_element, props::SCRIPT_ROOT, Page};
use crate::route_embed::HistoryMode;
use crate::viewport_pointer::Sheet;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::bytecode::Instruction;
use exact_plan::{
    ArmsId, BindingKind, BindingsRow, ComponentUsesRow, EventKind, NodesId, NodesRow, Opcode,
    RegionKind, StrId, Value,
};

/// A document scroller that no other visit covers. In a modal visit it stays a box.
macro_rules! page {
    () => {
        "[data-exact-scroll-document]:not([data-route-pane=\"\"][inert] *,[data-route-modal] *)"
    };
}
const PAGE: &str = page!();
const UNCOVERED: &str = ":not([data-route-pane=\"\"][inert] *,[data-route-modal] *)";

/// Whether a document scroller can stay in flow as the immediate presenter of a modal route.
pub(crate) fn modal_presenter(plan: &Plan) -> bool {
    selected(plan) && crate::output::has_overlay(plan) && !plan.facts.split_navigation
}

/// Selectors of the page that also find it in the presenter of a modal visit.
pub(crate) fn presented(plan: &Plan, source: String) -> String {
    if modal_presenter(plan) {
        source.replace("[inert] *", "[inert]:not([data-route-presenter]) *")
    } else {
        source
    }
}

/// Marks each covered route pane whose immediate next sibling is an active non-fullscreen modal.
pub(crate) fn presenter_runtime(holds_leaving: bool) -> String {
    let next = choose(
        holds_leaving,
        "stay(n.nextElementSibling)",
        "n.nextElementSibling",
    );
    format!(
        "function routePresenters(){{\
         for(const n of r.querySelectorAll('[data-route-pane]')){{\
         const m=n.inert&&n.getAttribute('data-route-pane')===''&&{next};\
         n.toggleAttribute('data-route-presenter',\
         !!(m&&m.hasAttribute('data-route-modal')&&!m.inert&&m.getAttribute('navigationpresentation')!=='fullscreen'));\
         }}}}"
    )
}

// The boxes around the page grow with it. A covered page keeps the window's size, so that it adds
// nothing to the document and its own boxes keep their places.
// A bar without a colour takes the one behind it, or the text would show through.
// A plain box or the body stacks as a column does, so that a short page fills the window.
const CSS: &str = concat!(
    "html{scrollbar-gutter:stable}",
    "@layer{body{background-color:Canvas}body :has(", page!(), "),:has(>", page!(), ")>header{background-color:inherit}:has(>", page!(), "):not([hidden]){display:flex;flex-direction:column}body:has(>", page!(), "){min-height:100dvh}}",
    page!(), "{overflow:clip visible!important;z-index:auto!important;height:auto!important;max-height:none!important;flex:1 0 auto!important;isolation:isolate}",
    "body :has(", page!(), "){position:relative!important;inset:auto!important;width:100%!important;height:auto!important;min-height:100dvh!important;flex:1 0 auto!important;box-sizing:border-box!important;isolation:isolate}",
    "html:has(", page!(), ") :is([data-route-pane=\"\"][inert],[role=tabpanel]:not([data-exact-scroll-document] *)):not(:has(", page!(), ")){max-height:100dvh!important}",
);
/// A block box would leave a short page at the height of its content.
const BLOCK_CSS: &str = concat!(":has(>", page!(), "):not([hidden]){display:flex!important}");
// Focus moves into an open dialog, which would scroll the page to one that stands at its top.
const DIALOG_CSS: &str = concat!("html:has(", page!(), "):has(dialog:modal){overflow:hidden}",);
const DIALOG_FIXED: &str = concat!(
    "html:has(",
    page!(),
    ") dialog:modal{position:fixed!important}",
);
// The window belongs to the presenter while a modal visit is open over its page. A page around the
// visits still scrolls, and the modal with it. WebKit does not notice a mark that an ancestor inside
// `:has()` gains, so the mark also has a `:has()` of its own.
const MODAL_LOCK: &str = concat!(
    "html:has([data-route-presenter]):has([data-route-presenter] ",
    page!(),
    "){overflow:hidden}"
);
/// A modal visit over a document scroller, or over one such modal. Over any other page it keeps the
/// place that its app gives it.
macro_rules! modal {
    () => {
        ":is(:has([data-exact-scroll-document]):not([data-route-modal]),:has([data-exact-scroll-document]):not([data-route-modal])+[data-route-modal]:not([navigationpresentation=fullscreen]))+[data-route-modal]:not([navigationpresentation=fullscreen])"
    };
}
// The modal is as high as the window at most, wherever its app puts it, and scrolls what does not fit.
const MODAL_CSS: &str = concat!(
    modal!(),
    "{position:fixed!important}@layer{",
    modal!(),
    "{max-height:100dvh;overflow:auto}}"
);

/// Modal visits without a vertical place would open under the whole presenter, so they fill the
/// window. One whose only edge is computed can lose it to `auto`. It then stands at the opposite
/// edge, and the automatic margin leaves it at its own edge while that one has a length.
fn unplaced_modals(plan: &Plan) -> String {
    use StyleId::{Bottom, InsetBlockEnd, InsetBlockStart, Top};
    let mut fill = Vec::new();
    let mut computed_top = Vec::new();
    let mut computed_bottom = Vec::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        if !crate::routes::split::owns_modal_presentation(plan, site) {
            continue;
        }
        // The literal of each edge that is not `auto`, or `None` for a computed one.
        let edges = |ids: [StyleId; 2]| {
            ids.into_iter()
                .filter_map(|id| first_style(plan, &node, id))
                .map(|edge| scalar_literal(plan, edge.expr))
                .filter(|edge| {
                    let word = edge.as_ref().and_then(Value::as_str);
                    !matches!(word, Some("auto" | "unset"))
                })
                .collect::<Vec<_>>()
        };
        let sites = match (
            &*edges([Top, InsetBlockStart]),
            &*edges([Bottom, InsetBlockEnd]),
        ) {
            ([], []) => &mut fill,
            ([None], []) => &mut computed_top,
            ([], [None]) => &mut computed_bottom,
            _ => continue,
        };
        sites.push(format!(
            r#"[data-k=n{site}],[data-k^="n{site}["],[data-k^="n{site}:"]"#
        ));
    }
    [
        (fill, "inset:0;inset-block:0!important"),
        (
            computed_top,
            "bottom:0!important;height:fit-content;margin-bottom:auto",
        ),
        (
            computed_bottom,
            "top:0!important;height:fit-content;margin-top:auto",
        ),
    ]
    .into_iter()
    .filter(|(sites, _)| !sites.is_empty())
    .map(|(sites, place)| format!("@layer{{{}:is({}){{{place}}}}}", modal!(), sites.join(",")))
    .collect()
}

/// Links to a part, focus and Page Down keep clear of the bar. The scroll margin puts the bar's own
/// controls inside that area too, or focus on one of them would move the page.
const HEADER_CSS: &str = concat!(
    ":has(>",
    page!(),
    ")>header{position:sticky!important;top:0!important;z-index:1!important}",
    "html{scroll-padding-top:var(--exact-page-bar,auto)}",
    ":has(>",
    page!(),
    ")>header *{scroll-margin:calc(-1*var(--exact-page-bar,0px)) 0 var(--exact-page-bar,0px)}",
);
/// Measures the bar again when a page or a header changes its size, which it also does when it is
/// hidden or shown. The session says when another page covers it. It measures in the next frame,
/// because an observer that starts to watch a box from its own callback reports an error to the page.
const HEADER_SCRIPT: &str = include_str!("page-header.js");
/// The page around an embedded app has a bar of its own to keep parts clear of, so each part of the
/// app states the room it needs.
const EMBED_HEADER_CSS: &str = concat!(
    ":has(>",
    page!(),
    ")>header{position:sticky!important;top:0!important;z-index:1!important}@layer{",
    page!(),
    " *{scroll-margin-top:var(--exact-page-bar,0px)}}",
);
/// The window as an embedded page sees it: its offsets begin where the app does, and its height is
/// the app's. An offset of 0 leaves the window where the app's top is in view.
const EMBED_PORT: &str = include_str!("page-embed.js");
/// A document with a session can add a page or a header.
const ADDED: &str = "new MutationObserver(later).observe(document.currentScript.parentElement,{childList:true,subtree:true});";

fn sites<'a>(plan: &'a exact_plan::Plan) -> impl Iterator<Item = (usize, NodesRow)> + 'a {
    plan.nodes.iter().enumerate().filter(move |(_, node)| {
        first_prop(plan, node, PropId::ScrollDocument)
            .is_some_and(|b| scalar_literal(plan, b.expr) == Some(Value::Bool(true)))
    })
}

/// Whether the window scrolls a page of the app, and whether one has a header.
pub(crate) type Facts = (bool, bool);

pub(crate) fn facts(plan: &Plan) -> Facts {
    *plan.facts.view.page_scroll.get_or_init(|| {
        let headed = |(site, node)| header(plan, site, &node).is_some();
        (sites(plan).next().is_some(), sites(plan).any(headed))
    })
}

pub(crate) fn selected(plan: &Plan) -> bool {
    facts(plan).0
}

/// Whether the window scrolls this box in every visit. In a modal visit it is a box.
pub(crate) fn scrolls(plan: &Plan, site: NodesId) -> bool {
    let word = |at: NodesId, id| {
        first_prop(plan, &plan.node(at), id).map(|b| scalar_literal(plan, b.expr))
    };
    let modal = |at| {
        word(at, PropId::NavigationPresentation)
            .is_some_and(|v| v.is_none_or(|v| v.as_str() != Some("none")))
    };
    word(site, PropId::ScrollDocument) == Some(Some(Value::Bool(true)))
        && !ancestry(plan, Some(site)).any(modal)
}

fn embedded(plan: &Plan) -> bool {
    plan.facts.route_options.embedded
}

/// A fragment shares the host's window, as does an embed without a document scroller.
pub(crate) fn places_window(plan: &Plan) -> bool {
    !plan.facts.route_options.hosted || selected(plan)
}

/// The pane still in view immediately below the top visit. A split marks its last column
/// even on a direct visit, before any history entry has recorded a sheet.
pub(crate) fn presenter_selector(plan: &Plan) -> Option<String> {
    use exact_plan::RoutePresentation::{ModalOnCompact, Sheet};
    if plan.scroll_sites().automatic.is_empty() {
        return None;
    }
    // A declared split projects these routes even when the embed has no sheet runtime.
    let columns = plan.facts.split_navigation && !plan.route_splits.is_empty();
    let split_modal = columns
        && plan
            .routes
            .iter()
            .any(|r| matches!(r.presentation, Sheet | ModalOnCompact));
    if !split_modal && !crate::output::has_overlay(plan) {
        return None;
    }
    if !plan.facts.split_navigation {
        let selector = choose(
            selected(plan),
            "[data-route-presenter]",
            crate::output::MODAL_PRESENTER,
        );
        return Some(selector.into());
    }
    let mut selectors = Vec::new();
    if columns {
        selectors.push(r#"[data-route-base=""]:has(+[data-route-top=true])"#.to_owned());
    }
    if let Some(sheet) = crate::routes::split::sheet_selector(plan).filter(|_| !embedded(plan)) {
        selectors.push(format!(
            "[data-route-top=false]:has(+[data-route-top=true]{sheet})"
        ));
    }
    (!selectors.is_empty()).then(|| selectors.join(","))
}

/// Whether a page can open at an offset of its own. The session places it.
pub(crate) fn offset(plan: &Plan) -> bool {
    offsets(plan).next().is_some()
}

pub(crate) fn offsets<'a>(
    plan: &'a Plan,
) -> impl Iterator<Item = (usize, PropId, BindingsRow)> + 'a {
    selected(plan)
        .then(|| sites(plan))
        .into_iter()
        .flatten()
        .flat_map(move |(site, node)| {
            [PropId::ScrollTop, PropId::ScrollLeft]
                .into_iter()
                .filter_map(move |id| {
                    let binding = first_prop(plan, &node, id)?;
                    crate::regions::included(plan, node.parent, node.arm)
                        .then_some((site, id, binding))
                })
        })
}

pub(crate) fn css(plan: &Plan) -> String {
    if !selected(plan) {
        return String::new();
    }
    let dialog = |(_, node)| plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "dialog");
    let dialogs = plan.nodes.iter().enumerate().any(dialog);
    let presenter = modal_presenter(plan);
    let fixed = format!(
        "{}{}",
        pick(dialogs, DIALOG_FIXED),
        optional(presenter, || MODAL_CSS.to_owned() + &unplaced_modals(plan))
    );
    let block = pick(blocks(plan), BLOCK_CSS);
    let css = if embedded(plan) {
        // The app's own root stands for the body. The rest of the document is not the app's.
        let own = format!("{CSS}{fixed}")
            .replace("html{scrollbar-gutter:stable}", "")
            .replace("html:has", "body:has")
            .replace("body", "[data-exact-app]");
        let header = pick(headed(plan), EMBED_HEADER_CSS);
        format!("{own}{block}{header}")
    } else {
        let header = pick(headed(plan), HEADER_CSS);
        format!(
            "{CSS}{block}{header}{}{}{fixed}",
            pick(dialogs, DIALOG_CSS),
            pick(presenter, MODAL_LOCK)
        )
    };
    presented(plan, css)
}

/// Whether a box that holds a page can be a block box.
fn blocks(plan: &Plan) -> bool {
    let mut holders = sites(plan).filter_map(|(_, node)| parent(plan, &node));
    holders.any(|id| shows(plan, id.0 as usize, "block"))
}

/// The values that a box's `display` can have, or none when the build cannot list them.
fn displays(plan: &Plan, at: usize) -> Option<Vec<String>> {
    let Some(binding) = first_style(plan, &plan.node(NodesId(at as u32)), StyleId::Display) else {
        return Some(Vec::new());
    };
    let mut found = Vec::new();
    let mut read = |value: &Value| Some(found.push(value.as_str()?.to_owned()));
    match scalar_literal(plan, binding.expr) {
        Some(value) => read(&value)?,
        None => exact_core_plan::binding_closed_values(plan, &binding, |value| read(&value))?,
    }
    Some(found)
}

fn shows(plan: &Plan, at: usize, word: &str) -> bool {
    displays(plan, at).is_some_and(|found| found.iter().any(|v| v == word))
}

/// The part of a script that a plan with a page needs.
pub(crate) fn select(plan: &Plan, choice: &str, source: &str) -> String {
    let source = select_template(source, choice, selected(plan));
    presented(plan, source.replace("$page", PAGE))
}

fn headed(plan: &Plan) -> bool {
    facts(plan).1
}

/// What the session's scroll code reads of the page.
pub(crate) fn session(plan: &Plan, source: &str) -> String {
    // The header's choice stands inside the document's.
    let source = select_template(source, "page-header", headed(plan));
    let source = select_template(
        &source,
        "embed-presenter",
        embedded(plan) && modal_presenter(plan),
    );
    select(plan, "document-scroll", &source)
}

/// The script that measures the bar, in each document that shows one or can come to show one.
pub(crate) fn publish(plan: &Plan, page: &mut Page) {
    let live = !page.activation.is_empty();
    let shown = |part| page.html.contains(part);
    if embedded(plan)
        || !headed(plan)
        || !live && !(shown("<header") && shown("data-exact-scroll-document"))
    {
        return;
    }
    let script = presented(plan, HEADER_SCRIPT.replace("$page", PAGE))
        .replace("/*added*/", pick(live, ADDED))
        // The session adopts the page's boxes by their places, so it may not find a script there.
        + pick(live && !page.adopts, "document.currentScript.remove();");
    page.run_fixed(&script);
}

/// Only offsets, scroll handlers and metrics refer to the port after the embed rewrites.
pub(crate) fn embed_port(plan: &Plan, script: &str) -> &'static str {
    pick(selected(plan) && script.contains("__page"), EMBED_PORT)
}

pub(crate) fn embed_bar(plan: &Plan) -> String {
    let bar = HEADER_SCRIPT
        .replace("document.documentElement", "r")
        .replace("document.querySelectorAll", "r.querySelectorAll")
        .replace("$page", PAGE)
        .replace("/*added*/", &ADDED.replace(SCRIPT_ROOT, "r"));
    optional(headed(plan), || presented(plan, bar))
}

/// A box that is always fixed to the window. It takes no space beside the page.
fn pinned(plan: &Plan, node: &NodesRow) -> bool {
    first_style(plan, node, StyleId::PositionType)
        .and_then(|b| scalar_literal(plan, b.expr))
        .is_some_and(|v| v.as_str() == Some("fixed"))
}

fn says_header(plan: &Plan, node: &NodesRow) -> bool {
    plan_element(plan, node).is_ok_and(|(tag, _)| tag == "header")
}

pub(crate) fn hears(plan: &exact_plan::Plan, node: &NodesRow) -> bool {
    let hears = |kind| crate::events::handles(plan, node, kind);
    hears(EventKind::Scroll) || hears(EventKind::Scrollend)
}

/// The listener of a plan where a page, or a `list` that grows with it, hears `scroll` or
/// `scrollend`, and the condition under which an element needs it. A list reports the row at its
/// top itself.
pub(crate) fn events(
    plan: &exact_plan::Plan,
    list: bool,
    after_scroll: bool,
) -> Option<(String, String)> {
    let page = sites(plan).any(|(_, node)| hears(plan, &node));
    let taken = [
        (page, "n.hasAttribute('data-exact-scroll-document')"),
        (
            list,
            "(s=>s&&s.port!==n&&!(s.scrollRecord&&row.event[0]==='scroll'))(windowLists.get(n))",
        ),
    ];
    let taken: Vec<_> = taken
        .iter()
        .filter_map(|&(on, test)| on.then_some(test))
        .collect();
    (!taken.is_empty()).then(|| {
        let source = select_template(include_str!("page-events.js"), "after-scroll", after_scroll);
        // What a visit covers does not follow the window, whether it is a page or a list.
        let source = source.replace("$page", choose(list, UNCOVERED, PAGE));
        (source, taken.join("||"))
    })
}

fn is_header(plan: &Plan, node: &NodesRow) -> bool {
    !pinned(plan, node) && says_header(plan, node)
}

fn header(plan: &Plan, site: usize, node: &NodesRow) -> Option<usize> {
    let owner = parent(plan, node)?;
    plan.nodes
        .iter()
        .enumerate()
        .take(site)
        .find_map(|(at, bar)| {
            (parent(plan, &bar) == Some(owner)
                && is_header(plan, &bar)
                && !exclusive(plan, node.arm, bar.arm))
            .then_some(at)
        })
}

/// Two boxes that never show together: the arms of one condition, or conditions that compare one
/// value with different texts, as the pages of a site compare the route's name.
fn exclusive(plan: &Plan, a: Option<ArmsId>, b: Option<ArmsId>) -> bool {
    let regions = |arm| plan.arm_path(arm).collect::<Vec<_>>();
    let other = regions(b);
    regions(a).iter().any(|&(arm, region)| {
        plan.region(region).kind != RegionKind::Each
            && other.iter().any(|&(against, r)| {
                if r == region {
                    return against != arm;
                }
                let (Some((left, x, on)), Some((right, y, off))) =
                    (compared(plan, arm), compared(plan, against))
                else {
                    return false;
                };
                left == right && if x == y { on != off } else { on && off }
            })
    })
}

/// The value and the text that an arm's condition compares, and whether the arm shows when they
/// are equal. The value is read where the condition stands.
fn compared(plan: &Plan, arm: ArmsId) -> Option<((Option<ArmsId>, Vec<Instruction>), u64, bool)> {
    let region = plan.region(plan.arm(arm).region);
    (region.kind == RegionKind::When).then_some(())?;
    let mut value = crate::plan::decode(plan, region.subject).ok()?;
    let [.., text, compare, _] = value[..] else {
        return None;
    };
    let equal = match (text.op, compare.op) {
        (Opcode::Str, Opcode::Eq) => true,
        (Opcode::Str, Opcode::Ne) => false,
        _ => return None,
    };
    value.truncate(value.len() - 3);
    let first = region.arms.iter().next() == Some(arm);
    Some(((region.arm, value), text.args[0], first == equal))
}

const BESIDE: &str = "a box beside the page's scroller would scroll away: move it into a `header` before the scroller, or into the scroller, where `position=\"sticky\"` and `bottom=0` pin it";

pub(crate) fn admit(plan: &Plan, census: &mut Census, standalone: bool, snapshot: bool) {
    // An app that keeps its address in the window's history has the window's scroll with it.
    let history = census.embed.as_ref().map(|embed| embed.history);
    let window = standalone || history == Some(HistoryMode::Document);
    let grant = pick(
        history.is_some(),
        ", or build it with `--history document` to give it the window",
    );
    if !window && crate::commands::selected(plan).scrolls_window {
        census.refuse("plan:script", format!("scrollBy(x, y): the window belongs to the page that embeds this app: name a scroller of the app, `scrollBy(\"id\", x, y)`{grant}"));
    }
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(word) = first_prop(plan, &node, PropId::ScrollDocument) else {
            continue;
        };
        let refusal = match scalar_literal(plan, word.expr) {
            Some(Value::Bool(false)) => continue,
            Some(_) if snapshot && offset(plan) => Err((site, "a page from `web.url_states` has no session that could place it: leave out `scrollTop` and `scrollLeft`".into())),
            Some(_) if window => check(plan, &census.pointer, site),
            Some(_) => Err((site, format!("the document belongs to the page that embeds this app, so its scroller stays a box: write `document=false`{grant}"))),
            None => Err((site, "`document` is written `true` or `false`: a page cannot move its scroll between a box and the window".into())),
        };
        if let Err((at, why)) = refusal {
            census.refuse(format!("node:{at}"), format!("scroll document: {why}"));
        }
    }
}

/// The styles of a box around the page whose value `check` reads.
const READ: [StyleId; 12] = [
    StyleId::Width,
    StyleId::Height,
    StyleId::MaxHeight,
    StyleId::Display,
    StyleId::FlexDirection,
    StyleId::OverflowX,
    StyleId::OverflowY,
    StyleId::PositionType,
    StyleId::Top,
    StyleId::Right,
    StyleId::Bottom,
    StyleId::Left,
];

/// The styles that a box around the page can have with any value: they change neither the page's
/// height nor where a bar can stay.
fn free(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        MaxWidth
            | MinHeight
            | FlexGrow
            | FlexShrink
            | FlexBasis
            | BoxSizing
            | PaddingLeft
            | PaddingRight
            | RowGap
            | ColumnGap
            | JustifyContent
            | AlignItems
            | AlignSelf
            | Direction
            | ZIndex
            | PointerEvents
            | BackgroundColor
            | BackgroundImage
            | TextColor
            | Opacity
            | ColorScheme
            | AccentColor
            | FontFamily
            | FontSize
            | FontStyle
            | FontWeight
            | LetterSpacing
            | LineHeight
            | TextAlign
            | Transition
            | Animation
            | Mode
    )
}

fn percent(plan: &Plan, binding: &BindingsRow) -> bool {
    let mut found = crate::plan::decode(plan, binding.expr).is_ok_and(|ops| {
        ops.iter()
            .any(|op| op.op == Opcode::Str && plan.str(StrId(op.args[0] as u32)).contains('%'))
    });
    // Also through a derived value.
    let _ = exact_core_plan::binding_closed_values(plan, binding, |value| {
        found |= value.as_str().is_some_and(|v| v.contains('%'));
        Some(())
    });
    found
}

/// Whether a place is in the page's scroller, or directly in it. The body of a component is in each
/// place that calls it, and the children of a call are where the call is.
fn within(
    plan: &Plan,
    site: usize,
    mut parent: Option<NodesId>,
    mut arm: Option<ArmsId>,
    deep: bool,
) -> bool {
    while let Some(id) = dom_parent(plan, parent, arm) {
        if id.0 as usize == site {
            return true;
        }
        if !deep {
            return false;
        }
        let node = plan.node(id);
        (parent, arm) = (node.parent, node.arm);
    }
    let Some((root, _)) = plan.arm_path(arm).last() else {
        return false;
    };
    let body = |call: &&ComponentUsesRow| plan.component_defs[call.def.0 as usize].arm == root;
    let mut calls = plan
        .component_uses
        .iter()
        .filter(body)
        .chain(deep.then(|| plan.fill_call(root)).flatten());
    calls.any(|call| within(plan, site, call.parent, call.arm, deep))
}

fn check(plan: &Plan, pointer: &Sheet, site: usize) -> Result<(), (usize, String)> {
    use StyleId::*;
    let node = &plan.node(NodesId(site as u32));
    // A style that depends on the pointer has a media rule and no single value.
    let style = |at: usize, id| {
        first_style(plan, &plan.node(NodesId(at as u32)), id)
            .map(|b| scalar_literal(plan, b.expr).filter(|_| !pointer.style(at as u32, id)))
    };
    let word = |at: usize, id, words: &[&str]| match style(at, id) {
        None => true,
        Some(value) => value.is_some_and(|v| v.as_str().is_some_and(|v| words.contains(&v))),
    };
    let zero = |at: usize, id| {
        style(at, id).flatten().is_some_and(|v| {
            matches!(v, Value::Number(0.0)) || matches!(v.as_str(), Some("0" | "0px"))
        })
    };
    let refuse = |at: usize, why: &str| Err((at, why.to_owned()));
    let edges = [Top, Right, Bottom, Left];
    let logical = [
        InsetBlockStart,
        InsetBlockEnd,
        InsetInlineStart,
        InsetInlineEnd,
    ];
    let placed = |at: usize, ids: &[StyleId]| ids.iter().any(|&id| style(at, id).is_some());
    let flows = |at: usize| {
        word(at, PositionType, &["static", "relative"])
            && !placed(at, &edges)
            && !placed(at, &logical)
    };
    // Auto margins centre a box, and it gets no wider.
    let centred = |at: usize, id| {
        matches!(id, MarginLeft | MarginRight) && style(at, id).is_some() && word(at, id, &["auto"])
    };
    let pane = |site| crate::routes::split::pane(plan, site);
    let panel = |site| crate::output::is_tabpanel(plan, site);
    if node.node_type != NodeType::ScrollView as u8 {
        return refuse(site, "only a `scroll` can be the page's own scroll");
    }
    let boxed = [
        ScrollSnapType,
        ScrollPaddingTop,
        ScrollPaddingRight,
        ScrollPaddingBottom,
        ScrollPaddingLeft,
        ScrollBehavior,
        ScrollbarWidth,
        ScrollTimelineName,
        OverscrollBehaviorX,
        OverscrollBehaviorY,
    ];
    if !word(site, OverflowX, &["visible", "hidden", "clip"])
        || !word(site, OverflowY, &["auto", "scroll"])
        || placed(site, &boxed)
    {
        return refuse(site, "the window scrolls the page, up and down: leave out the styles of a box that scrolls, such as `overflow-x`, `overflow-y=\"hidden\"`, `scroll-padding` and `scrollbar-width`, or put a `scroll` with them inside the page");
    }
    let kept = first_prop(plan, node, PropId::ScrollRestoration)
        .is_none_or(|b| scalar_literal(plan, b.expr).is_some_and(|v| v.as_str() == Some("auto")));
    if !kept {
        return refuse(site, "the window's place belongs to the browser's history: leave out `scroll-restoration`, or write `document=false`");
    }
    if placed(site, &[Order, AspectRatio, ContentVisibility]) {
        return refuse(site, "the page is as tall as its content and stands below its header: put `order`, `aspect-ratio` and `content-visibility` on a box inside it");
    }
    if !flows(site) || pane(site) || panel(site) {
        return refuse(site, "a position, `navigationKey` and `role=\"tabpanel\"` belong on a box around the page's scroller: give the scroller `flex=1 min-height=0` inside it");
    }
    let widens = |sides: &[StyleId]| {
        let mut sides = sides.iter();
        sides.any(|&id| style(site, id).is_some() && !zero(site, id) && !centred(site, id))
    };
    let wide = |words: &[&str]| {
        let mut ids = [Width, MinWidth].into_iter();
        ids.any(|id| !word(site, id, words) && !zero(site, id))
    };
    let bordered = placed(site, &[BoxSizing]) && word(site, BoxSizing, &["border-box"]);
    let inner = [PaddingLeft, PaddingRight, BorderWidthLeft, BorderWidthRight];
    let around = widens(&[MarginLeft, MarginRight]) || !bordered && widens(&inner);
    // A page that is not stretched takes the width of its widest row.
    let shrinks = centred(site, MarginLeft)
        || centred(site, MarginRight)
        || !word(site, AlignSelf, &["auto", "stretch"])
        || parent(plan, node).is_some_and(|id| !word(id.0 as usize, AlignItems, &["stretch"]));
    let loose = shrinks && word(site, Width, &["auto"]);
    if wide(&["auto", "100%"]) || wide(&["auto"]) && around || loose {
        return refuse(site, "the page could be wider than the window: write `max-width` for a narrower page, and `width=\"100%\"` for one that is centred or aligned, with `box-sizing=\"border-box\"` and no side margins but `auto`");
    }
    if plan.events(node).any(|event| event == EventKind::Refresh) {
        return refuse(site, "the browser owns the pull at the top of a page, so the box reports no `refresh`: write `document=false` to keep the box");
    }
    if crate::routes::split::selected(plan) || crate::routes::split::sheet_selector(plan).is_some()
    {
        return refuse(site, "a `modal` route, `navigationSplit` or `navigationDetent` can show two visits at once. The window can scroll only one. Write `document=false` to scroll each box");
    }
    let bar = header(plan, site, node);
    if let Some(at) = bar.filter(|&at| placed(at, &[Order])) {
        return refuse(
            at,
            "the page's header stands above the page: leave out `order`",
        );
    }
    let mut child = (site, node.clone());
    for id in ancestry(plan, parent(plan, node)) {
        let (at, owner) = (id.0 as usize, plan.node(id));
        let view = NodeType::from_wire(owner.node_type) == Some(NodeType::View)
            && !crate::routes::dialog_or_popover(plan, at);
        if !view {
            return refuse(at, "only plain boxes can stand around the page's scroller");
        }
        let fills = flows(at)
            || word(at, PositionType, &["absolute"]) && edges.iter().all(|&id| zero(at, id));
        let sized = word(at, Height, &["auto", "100%", "100vh", "100dvh"])
            && word(at, Width, &["auto", "100%"])
            && word(at, MaxHeight, &["none"]);
        if !fills || !sized {
            return refuse(at, "a box around the page's scroller fills the window: give it `height=\"100%\"`, `flex=1 min-height=0`, or `position=\"absolute\" inset=0`");
        }
        // One rule makes the boxes that hold a page columns, and it would show a hidden one.
        let shown = displays(plan, at).filter(|_| !pointer.style(at as u32, Display));
        let fits = shown.is_some_and(|found| {
            let known = |v: &String| matches!(v.as_str(), "flex" | "block" | "none");
            let hides = found.iter().any(|v| v == "none");
            found.iter().all(known) && !(hides && child.0 == site && blocks(plan))
        });
        if !fits {
            return refuse(at, "a box around the page's scroller fills the window as a column: leave out `display`, or write a condition with `flex` and `none` only");
        }
        let rows = style(at, FlexDirection).is_none() && !word(at, Display, &["block"]);
        if rows || !word(at, FlexDirection, &["column"]) {
            return refuse(
                at,
                "a box around the page's scroller stacks its header and the page: write `column`",
            );
        }
        let bare = bindings(plan, &owner)
            .filter(|b| b.kind == BindingKind::Style)
            .filter_map(|b| StyleId::from_bit(b.id.into()))
            .all(|id| free(id) || READ.contains(&id) || centred(at, id) || zero(at, id));
        if !bare || !word(at, OverflowX, &["visible"]) || !word(at, OverflowY, &["visible"]) {
            return refuse(at, "a box around the page's scroller has only width, colour, text style, inline padding and `auto` margins, and no block padding, border, overflow or transform: move the other styles into the scroller");
        }
        for (other, sibling) in plan.nodes.iter().enumerate() {
            if other == child.0 || Some(other) == bar || parent(plan, &sibling) != Some(id) {
                continue;
            }
            let fixed = pinned(plan, &sibling);
            if fixed && headed(plan) && says_header(plan, &sibling) {
                return refuse(other, "one rule keeps the headers of all pages at the top: write `position=\"fixed\"` on the `header` of each page, or on none");
            }
            let apart = fixed
                || exclusive(plan, child.1.arm, sibling.arm)
                || pane(other) && pane(child.0)
                || panel(other) && panel(child.0)
                || crate::routes::dialog_or_popover(plan, other)
                || sibling.node_type == NodeType::Head as u8;
            if !apart {
                return refuse(other, BESIDE);
            }
        }
        // A header is never in a body that calls share.
        let mut calls = plan.component_uses.iter();
        if calls.any(|call| {
            dom_parent(plan, call.parent, call.arm) == Some(id)
                && !exclusive(plan, child.1.arm, call.arm)
        }) {
            return refuse(at, BESIDE);
        }
        child = (at, owner);
    }
    // The covered one of two mounted visits may not stay in the flow, so the build must know them.
    let boxes: Vec<_> = ancestry(plan, parent(plan, node))
        .map(|id| id.0 as usize)
        .collect();
    let mut regions = plan.arm_path(node.arm);
    let looped = regions.any(|(_, id)| plan.region(id).kind == RegionKind::Each)
        && !boxes.iter().any(|&at| panel(at));
    let marked = crate::routes::joined(plan) && boxes.iter().any(|&at| pane(at));
    if looped && crate::routes::layered(plan) && !marked {
        return refuse(site, "the web build cannot tell when another page covers this one: write the pages in `for e in stack(nav)`, each in a box with a `navigationKey`, inside a box with `navigate=`");
    }
    for (at, inner) in plan.nodes.iter().enumerate() {
        let part = [Height, MinHeight, MaxHeight]
            .into_iter()
            .filter_map(|id| first_style(plan, &inner, id))
            .any(|b| percent(plan, &b));
        if part && within(plan, site, inner.parent, inner.arm, false) {
            return refuse(at, "the page is as tall as its content, so a height in percent has nothing to measure: use `100dvh` or no height");
        }
        let stuck = bar.is_some()
            && !pinned(plan, &inner)
            && !word(at, PositionType, &["static", "relative", "absolute"])
            && placed(at, &[Top, InsetBlockStart])
            && within(plan, site, inner.parent, inner.arm, true);
        if stuck {
            return refuse(
                at,
                "a box that sticks to the top would hide under the page's `header`: put it in the header",
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "page_scroll_tests.rs"]
mod tests;
