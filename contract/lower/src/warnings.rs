//! Lowering's warnings (@ref LLP 1116 D6): what compiles and runs but is
//! not what the author meant, where a host would drop it without a word.
//! Beside the refusals (`lint.rs`, [`crate::lower_all`]), never instead of
//! them: a warning fails no build and no test, and names its repair as a
//! refusal does.
//!
//! Each check names what it can establish from the expanded root, as lowering reads it.
//! Unexpanded uses and slots, and computed roles and types, stay unknown.

use crate::repeats::{Once, Repeats};
use crate::tags::AttrTarget;
use crate::LowerError;
use contract_syntax::{
    Attr, Binding, Component, Expr, FnDecl, Node, Span, StyleDecl, TemplatePart,
};
use contract_types::Checked;
use exact_kernel_style::StyleId;
use std::collections::BTreeSet;

mod borders;
mod byte_bound;
mod calls;
mod clock;
mod container;
mod contrast;
mod counts;
pub(crate) mod described;
pub(crate) mod first_page;
mod fixed_beside;
mod fixed_height;
mod fixed_text;
mod geometry;
mod header_bar;
mod idle_button;
mod launch;
pub(crate) mod line_height;
mod live_page;
mod lowest_param;
mod miswiring;
pub(crate) mod names;
mod navigation_back;
mod nested_header;
mod parts;
mod plain_field;
mod required_header;
pub(crate) mod roles;
mod root_replace;
mod routeless_header;
mod row_inset;
mod row_motion;
mod rows;
mod saved_size;
mod screens;
mod scroll_bound;
mod shared_then;
mod shared_twice;
mod sounds;
mod stale_answer;
mod states;
mod surfaces;
mod svg;
mod tabs;
mod text_styles;
mod title;
mod transform;
mod transform_drag;
mod unheard_failure;
mod unshown_app;
pub use unshown_app::unshown_app;
mod untranslated;
pub(crate) mod visits;
mod width;
use required_header::Spot;
pub(crate) use width::horizontal_flex;

/// At most this many warnings from one compile, and then a line that counts the rest. The places
/// of one id and message count as one, though each is a warning of its own. A blank
/// SF Symbol's uses, `forma-unreachable` and colours that stay one scheme follow, each site
/// briefly: a repair of the first twenty would only show the next.
pub const MAX_WARNINGS: usize = 20;

/// What V11 refuses over the expanded root: a control with no name, and `press` on an
/// element that is no control (LLP 1172.024 V11). And a header that is not the navigation
/// bar that it requires. Lowering runs it whether or not it collects warnings.
pub(crate) fn refusals_view(
    file: &contract_syntax::File,
    expanded: &contract_syntax::Expanded,
    cx: &crate::cx::LowerCx,
) -> (Vec<LowerError>, Vec<described::Finding>) {
    let repeats = Repeats::of(&expanded.root.view, expanded.repeats);
    let (mut refused, described) = names::refusals(file, expanded, &repeats);
    let mut view = std::borrow::Cow::Borrowed(expanded.root.view.as_slice());
    cx.ios_hints.apply(&mut view);
    // The hints copy what they change, so that view has repeats of its own.
    let hinted = Repeats::of(&view, expanded.repeats);
    refused.extend(required_header::refusals(&view, file, &hinted));
    refused.extend(crate::grouped::count::refusals(
        expanded,
        &repeats,
        file,
        cx.named_host.or(cx.shortcut_platform),
    ));
    (refused, described)
}

/// Every warning the checked file earns on `platform`, in source order of its checks.
pub fn warnings(checked: &Checked<'_>, platform: Option<&'static str>) -> Vec<LowerError> {
    let cx = crate::cx::LowerCx {
        shortcut_platform: platform,
        named_host: platform,
        ..Default::default()
    };
    with_text_styles(&cx, checked, &TextStyles::new(), Vec::new())
}

/// An element's attributes over the rows of its class.
pub(crate) fn class_rows(
    attrs: &[contract_syntax::Attr],
    styles: &[contract_syntax::StyleDecl],
) -> Vec<contract_syntax::Attr> {
    let rows = width::rows(attrs, styles).unwrap_or_default();
    rows.into_iter().cloned().collect()
}

pub(crate) use text_styles::TextStyles;

pub(crate) fn with_text_styles(
    cx: &crate::cx::LowerCx,
    checked: &Checked<'_>,
    lowered: &TextStyles,
    mut out: Vec<LowerError>,
) -> Vec<LowerError> {
    let root = &checked.expanded.root;
    let repeats = Repeats::of(&root.view, checked.expanded.repeats);
    let controlled = roles::controlled(&root.view, &repeats);
    let outlet = contract_syntax::inline::routes::declared_router(checked.file).is_some();
    let ios = crate::icons::concerns_ios(cx);
    let mut view = std::borrow::Cow::Borrowed(root.view.as_slice());
    cx.ios_hints.apply(&mut view);
    // The hints copy what they change, so that view has repeats of its own.
    let hinted = Repeats::of(&view, checked.expanded.repeats);
    if ios {
        routeless_header::check(checked, &view, &hinted, &mut out);
    }
    // Track the navigation root (the outermost `navigationKey`) and its `navigationBack`.
    crate::menu_rows::notes(&root.view, &repeats, &mut out);
    crate::symbols::tints(&root.view, checked.file, lowered, &repeats, &mut out);
    let mut once = Once::new(&hinted);
    let mut stack: Vec<_> = view
        .iter()
        .enumerate()
        .rev()
        .map(|(index, node)| {
            let spot = if index == 0 { Spot::Root } else { Spot::Deeper };
            (node, false, None, spot)
        })
        .collect();
    let (mut seen, mut platform) = (BTreeSet::new(), Vec::new());
    let mut symbols = crate::symbols::Seen::new();
    let mut transform_drag = false;
    let calls = calls::Calls::new(checked.file, &checked.expanded);
    let mut nested = roles::NestedButtons::new(&calls, &hinted);
    while let Some((node, in_root, back, spot)) = stack.pop() {
        out.extend(nested.check(node));
        match node {
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                instance,
                ..
            } => {
                // A component used twice is inlined twice: one line for its source.
                let span = node.span();
                let fresh = seen.insert((span.source_id, span.line, span.col, span.end_col));
                // @ref LLP 1116.007 D3.1 — a symbol by another spelling than its role.
                let image = positional.first().filter(|_| tag == "image");
                let tip = attrs.iter().find(|a| a.name == "tipImage");
                for source in image.into_iter().chain(tip.map(|a| &a.value)) {
                    let said = crate::symbols::aliases(cx, source, &mut platform, &mut symbols);
                    out.extend(said);
                }
                let variant = image.and_then(|source| crate::symbols::variant(source, attrs));
                out.extend(variant.filter(|_| fresh));
                out.extend(roles::dialog_role(tag, attrs, span).filter(|_| fresh));
                // The same text component can be a grouped title in one use and body text in another.
                out.extend(roles::level_without_heading(tag, attrs).filter(|_| {
                    !matches!(lowered.get(&(span, *instance, tag.clone())), Some(Some(style)) if style.implicit_heading)
                }));
                out.extend(
                    roles::keys(attrs, children, span, &controlled, cx.named_host)
                        .filter(|_| fresh),
                );
                if fresh {
                    line_height::multiplier(attrs, &mut out);
                }
                // Inlined props can change clipping. distinct_errors merges repeated warnings.
                if crate::tags::paragraph(tag) {
                    out.extend(visible_ellipsis(attrs, &checked.file.styles));
                }
                transform_drag |= has(attrs, "transformDragFor");
                let keyed = has(attrs, "navigationKey");
                // @ref LLP 1116.010 D5 — a name or a key that meets nothing.
                miswiring::swipe(attrs, children, fresh, &mut out);
                if tag == "image" {
                    miswiring::image_source(positional.first(), fresh, &mut out);
                }
                if keyed && !in_root {
                    let declared = checked.file.routes.as_ref().map(|r| r.span);
                    miswiring::navigation_keys(attrs, children, declared, fresh, &mut out);
                }
                miswiring::navigation_split(tag, attrs, keyed, keyed && !in_root, fresh, &mut out);
                let has_back = has(attrs, "navigationBack");
                let screen = keyed && !has_back;
                let route = in_root && screen;
                // Hiding the navigation bar leaves the bottom toolbar available (LLP 1123).
                if ios && (spot == Spot::Screen || spot == Spot::Child && screen) {
                    header_bar::toolbar_order(children, &checked.file.styles, &mut out);
                }
                // A route that says it has no bar (LLP 1115.000 D5.2) draws its header as written.
                let no_bar = literal(attrs, "navigationBar") == Some("none");
                if ios && route && !no_bar {
                    let styles = &checked.file.styles;
                    header_bar::route_header(children, &[], styles, &mut out);
                    nested_header::nested_header(children, "", &mut out);
                    fixed_beside::fixed_beside((tag, attrs), children, styles, &mut out);
                }
                if let (true, Some(name)) = (ios && route, back) {
                    drawn_back(attrs, children, name, &mut out);
                }
                if ios && fresh {
                    tabs::above_tabs(children, &checked.file.styles, &mut out);
                }
                if literal(attrs, "role") == Some("tablist") {
                    tabs::single_tab(node, &mut out);
                    tabs::search_tab(node, &mut out);
                }
                let next_back = if keyed && !in_root {
                    literal(attrs, "navigationBack").filter(|name| !name.is_empty())
                } else {
                    back
                };
                let next_in_root = in_root || keyed;
                // An outlet supplies the root key. A manual stack can put only navigationBack on main.
                let root = has_back || spot == Spot::Root && (keyed || outlet);
                let next = spot.element(root, attrs);
                if once.first(children, || (next_in_root, next_back, next)) {
                    stack.extend(
                        children
                            .iter()
                            .rev()
                            .map(|n| (n, next_in_root, next_back, next)),
                    );
                }
            }
            other => {
                let next = spot
                    .block(other, spot == Spot::Root)
                    .unwrap_or(Spot::Deeper);
                for list in other.child_lists().rev() {
                    if once.first(list, || (in_root, back, next)) {
                        stack.extend(list.iter().rev().map(|n| (n, in_root, back, next)));
                    }
                }
            }
        }
    }
    crate::symbols::in_data(cx, checked.file, &mut platform, &mut symbols, &mut out);
    (checked.file.styles.iter()).for_each(|s| line_height::multiplier(&s.attrs, &mut out));
    crate::labelled_by::repeated(&checked.expanded, &repeats, &mut out);
    idle_button::check(&root.view, &mut Once::new(&repeats), &mut out);
    out.extend(screens::screen_by_state(checked, &repeats));
    // A `replace` the router refuses on a root route's screen, a `select` after a push.
    out.extend(root_replace::router(checked));
    out.extend(counts::count_plural(checked, &repeats));
    // @ref LLP 1116.016 D4 — a row that searches another data list; LLP 1017.003 D3, its own; LLP 1142 D6, a key by position.
    out.extend(rows::row_lookup(checked, &repeats));
    // @ref LLP 1116.020 D1 — a `delete=` no list row holds.
    out.extend(crate::swipe_rows::unplaced(
        &root.view,
        &checked.file.styles,
        cx.shortcut_platform,
        &repeats,
    ));
    // @ref LLP 1116.011 D2.1 — a RoundButton label of more than a word.
    out.extend(parts::round_button_label(checked));
    // @ref LLP 1116.020 D5 — an empty state drawn as a list's row.
    out.extend(parts::empty_state_in_list(checked));
    // @ref LLP 1116.021 D7 — a summary card in a grouped list's card.
    out.extend(parts::summary_card_in_list(checked));
    // @ref LLP 1121 D8 — a node's own state part it never meets.
    states::dead(checked, &repeats, &mut out);
    clock::performance_now(root, checked.file, &repeats, &mut out);
    sounds::undeclared(checked, &repeats, &mut out);
    geometry::unnamed(checked, &repeats, &mut out);
    navigation_back::unnamed(checked, &repeats, &mut out);
    if transform_drag {
        transform::owners(checked, &mut out);
        transform_drag::check(&root.view, &checked.file.styles, &mut out);
    }
    // @ref LLP 1027.005 D6 — an identifying argument of the launch's own.
    launch::launch_identity(root, checked.file, &mut out);
    // @ref LLP 1240.002 D4 — gating a `keep` resource on `!pending(r)` / `r is Ok` hides commit 0.
    launch::keep_gated_by_pending(checked, &repeats, &mut out);
    stale_answer::check(checked, &repeats, &mut out);
    if cx.named_host != Some("web") {
        live_page::check(checked, &mut out);
        // The web publisher refuses such a record.
        surfaces::unknown(checked, &repeats, &mut out);
    }
    first_page::check(checked, &repeats, &mut out);
    saved_size::check(checked, &mut out);
    row_motion::check(&root.view, &checked.file.styles, &repeats, &mut out);
    if matches!(
        cx.named_host,
        Some("ios" | "macos" | "android" | "linux" | "windows")
    ) {
        row_inset::check(&root.view, &checked.file.styles, &calls, &repeats, &mut out);
    }
    untranslated::check(checked, &calls, &repeats, &mut out);
    unheard_failure::check(checked, &repeats, &mut out);
    out.extend(unshown_app(checked.file));
    byte_bound::check(checked, &repeats, &mut out);
    fixed_height::check(checked, cx.named_host, &repeats, &mut out);
    fixed_text::check(checked, cx.named_host, &repeats, &mut out);
    shared_then::check(checked, &mut out);
    shared_twice::check(&root.view, &checked.file.styles, &repeats, &mut out);
    lowest_param::check(checked, &repeats, &mut out);
    let styles = width::StyleIndex::new(&checked.file.styles);
    width::width_padding(&root.view, &styles, &calls, &repeats, &mut out);
    scroll_bound::scroll_grows(&root.view, &checked.file.styles, &repeats, &mut out);
    let hosts = crate::icons::shipped(cx);
    let ios = !hosts.is_empty() && hosts.iter().all(|t| t.name == "ios");
    container::flex_on_block(&root.view, &checked.file.styles, ios, &repeats, &mut out);
    width::text_px_width(&root.view, &styles, &calls, lowered, &repeats, &mut out);
    svg::use_foreign_object(&root.view, &repeats, &mut out);
    borders::check(&root.view, &checked.file.styles, &repeats, &mut out);
    if cx.ios_target {
        plain_field::check(root, &checked.file.styles, &repeats, &mut out);
    }
    out.extend(
        contract_analyze::warnings(checked)
            .into_iter()
            .map(|e| LowerError {
                id: e.id,
                message: e.message,
                span: e.span,
            }),
    );
    // @ref LLP 1121 D15 — the design's values of params the app no longer has.
    if let Some(source) = &checked.file.design {
        if let Ok(design) = exact_forma::parse(&source.text) {
            let params = crate::params::tokens(checked.file);
            out.extend(crate::anatomy::unknown_params(
                &design,
                &params,
                checked.file,
                source.source_id,
            ));
        }
    }
    let left = crate::warning_rank::keep_first(&mut out);
    // One that stands for others is not counted at each of them yet. Kept, it makes the caller
    // read the view again with these calls apart.
    let shared = checked.expanded.shared_calls();
    let stands = |w: &LowerError| shared.standing(w.span, &w.message).next().is_some();
    out.extend(left.into_iter().filter(stands));
    out.extend(platform);
    crate::control_roles::unreachable(cx, &root.view, &checked.file.styles, &repeats, &mut out);
    crate::style_hosts::undrawn(cx, &root.view, &checked.file.styles, &mut out);
    one_scheme(
        root,
        &checked.file.styles,
        &checked.file.fns,
        crate::theme::theme_decl(checked.file).as_ref(),
        &Tokens {
            one: crate::theme::one_scheme_tokens(checked.file),
            design: checked.file.theme.is_none(),
        },
        &repeats,
        &mut out,
    );
    crate::error::distinct_errors(crate::theme::shown_errors(cx, out))
}

/// What the one-scheme warning knows of the app's tokens (LLP 1121 D3).
struct Tokens {
    /// The tokens one colour in light and dark, not marked `scheme=fixed`,
    /// with that colour and whether in every tuple (`theme::one_scheme_tokens`).
    one: Vec<(String, String, bool)>,
    /// The tokens are a design's (`app.forma`), which can mark one, not an inline `theme`'s.
    design: bool,
}

fn has(attrs: &[Attr], name: &str) -> bool {
    attrs.iter().any(|a| a.name == name)
}

fn visible_ellipsis(attrs: &[Attr], styles: &[StyleDecl]) -> Option<LowerError> {
    let own = attrs.iter().rfind(|a| a.name == "text-overflow");
    let class = attrs.iter().find(|a| a.name == "class");
    let site = own.or(class)?;
    let folded = class.map(|a| contract_syntax::class::fold_expr(&a.value));
    for branch in crate::control_roles::Rows::classes(folded.iter(), styles) {
        let rows = branch.into_iter().chain(attrs);
        let last = |name: &str| rows.clone().rfind(|a| a.name == name);
        let may_be = |name, words: &[&str]| {
            last(name).is_some_and(|a| {
                style_leaves(a)
                    .into_iter()
                    .any(|v| matches!(v, Expr::Str(s, _) if words.contains(&s.trim())))
            })
        };
        if !may_be("text-overflow", &["ellipsis"]) || !may_be("white-space", &["nowrap", "pre"]) {
            continue;
        }
        // A positive clamp supplies overflow:hidden unless an explicit row overrides it.
        let clamped = last("line-clamp").is_some_and(|a| {
            style_leaves(a).into_iter().all(|v| match v {
                Expr::Str(s, _) => s.trim().parse::<u32>().is_ok_and(|n| n > 0),
                _ => v.numeric_literal().is_some_and(|n| n > 0.),
            })
        });
        if crate::overflow::Overflow::may_show_x(rows, clamped) {
            return Some(LowerError {
                id: "lower-visible-ellipsis",
                message: r#"With visible overflow, the web lets the line run past the box even when a native label shows an ellipsis. For `text-overflow="ellipsis"`, add overflow="hidden" to this element."#.into(),
                span: site.span,
            });
        }
    }
    None
}

fn style_leaves(a: &Attr) -> Vec<&Expr> {
    let mut leaves = Vec::new();
    crate::theme::leaves(
        crate::values::style_input(&a.value),
        &mut Vec::new(),
        &mut leaves,
    );
    leaves
}

fn styled_attrs(tag: &str, attrs: &[Attr], styles: &[StyleDecl]) -> Option<Vec<Attr>> {
    let unwritten: Vec<_> = crate::tags::tag(tag)?
        .fixed_styles
        .iter()
        .map(|(id, value)| (*id, Expr::Str((*value).into(), Span::default())))
        .collect();
    let class = crate::class::rows(
        attrs,
        &|name| {
            styles
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.attrs.as_slice())
        },
        &unwritten,
    )
    .ok()?
    .map(|(_, rows)| rows)
    .unwrap_or_default();
    Some(
        class
            .into_iter()
            .chain(attrs.iter().filter(|a| a.name != "class").cloned())
            .collect(),
    )
}

fn bar_heading(tag: &str, attrs: &[Attr]) -> bool {
    (tag == "text" && literal(attrs, "role") == Some("heading"))
        || (tag == "input" && literal(attrs, "toolbarPlacement") == Some("title"))
}

/// An attribute's value when it is a string literal (the last one written).
fn literal<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a str> {
    match attrs
        .iter()
        .rev()
        .find(|a| a.name == name)
        .map(|a| &a.value)
    {
        Some(Expr::Str(v, _)) => Some(v),
        _ => None,
    }
}

/// Whether an attribute is written with a value the compiler cannot read.
fn computed(attrs: &[Attr], name: &str) -> bool {
    attrs
        .iter()
        .rev()
        .find(|a| a.name == name)
        .is_some_and(|a| !matches!(a.value, Expr::Str(..)))
}

/// The plain boxes a bar's walk looks inside (LLP 1075.003 §9.10).
pub(crate) const BOXES: &[&str] = &[
    "view", "box", "column", "row", "header", "nav", "section", "footer", "article", "aside",
    "main",
];

fn kids(node: &Node) -> &[Node] {
    match node {
        Node::Element { children, .. } => children,
        _ => &[],
    }
}

// Document metadata contributes no box to a route or its bar.
pub(crate) fn metadata(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => {
            crate::tags::tag(tag).is_some_and(|t| t.node_type.is_metadata())
        }
        Node::When { .. }
        | Node::Match { .. }
        | Node::MatchArms { .. }
        | Node::Each { .. }
        | Node::Let { .. }
        | Node::WithStyle { .. } => node.children().all(metadata),
        Node::Empty(_) => true,
        _ => false,
    }
}

fn after_metadata(nodes: &[Node]) -> &[Node] {
    &nodes[nodes.iter().take_while(|node| metadata(node)).count()..]
}

/// The `header`s that may be a route's first child: its first node, or the
/// first node of a branch of the `if`s and `match`es it opens with, each
/// of which may yield nothing and leave the next to be first.
fn first_headers<'a>(children: &'a [Node], out: &mut Vec<&'a Node>) {
    for node in children {
        match node {
            node if metadata(node) => continue,
            Node::When {
                then, otherwise, ..
            } => {
                first_headers(then, out);
                first_headers(otherwise, out);
            }
            Node::Match { some, none, .. } => {
                first_headers(&some.1, out);
                first_headers(none, out);
            }
            Node::Element { tag, .. } => {
                if tag == "header" {
                    out.push(node);
                }
                return;
            }
            _ => return,
        }
    }
}

/// `lower-back-twice`: a route draws its own Back control (the element
/// whose `id` the root's `navigationBack` names) where iOS shows the system
/// Back too (LLP 1115.000 D5.2). Every pushed route has the navigation bar
/// unless it says `navigationBar="none"`, and the bar's Back presses the
/// authored control (LLP 1115 D5), so a control drawn in the page is a
/// second Back on the same screen.
///
/// A control in the route's first `header` is not drawn there on iOS: when
/// the header is the bar it is the bar's Back button, and a header that is
/// no bar is `lower-header-no-bar`'s to name. A sheet (`modal`,
/// `fullscreen`) is the first route of its own stack, with no system Back.
/// A computed `navigationBar`, `navigationPresentation`, `id` or `display`
/// is given the benefit of the doubt.
fn drawn_back(route: &[Attr], children: &[Node], name: &str, out: &mut Vec<LowerError>) {
    if has(route, "navigationBar") && matches!(literal(route, "navigationBar"), None | Some("none"))
    {
        return;
    }
    if has(route, "navigationPresentation") && literal(route, "navigationPresentation") != Some("")
    {
        return;
    }
    let mut headers = Vec::new();
    first_headers(children, &mut headers);
    let mut stack: Vec<&Node> = children.iter().rev().collect();
    while let Some(node) = stack.pop() {
        if headers.iter().any(|h| std::ptr::eq(*h, node)) {
            continue;
        }
        match node {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                // Not drawn in the page: hidden, or shown over it when it
                // opens. A `display` the compiler cannot read is the benefit.
                if literal(attrs, "display") == Some("none")
                    || computed(attrs, "display")
                    || has(attrs, "popover")
                    || tag == "dialog"
                {
                    continue;
                }
                if literal(attrs, "id") == Some(name) {
                    out.push(LowerError {
                        id: "lower-back-twice",
                        message: format!("this is the route's Back control (`id=\"{name}\"`, which the root's `navigationBack` names), drawn in the page: on iOS a pushed route's navigation bar has the system Back button, which presses this one, so the screen shows two. Delete it, and the platform's Back still goes back (the bar's button, the edge swipe, the browser's Back), through the root's `navigate` or the router's own back; or move it into the route's `header` beside one `text role=\"heading\"`, where it is the bar's Back button; or, for a full-bleed screen that draws its own chrome, say `navigationBar=\"none\"` on the route (`contract vocab navigation-stack`)"),
                        span: node.span(),
                    });
                    continue;
                }
                stack.extend(children.iter().rev());
            }
            other => {
                for list in other.child_lists().rev() {
                    stack.extend(list.iter().rev());
                }
            }
        }
    }
}

/// What a colour property paints, for the role its repair names.
#[derive(Clone, Copy)]
enum Paints {
    Text,
    Surface,
    Line,
    Accent,
}

impl Paints {
    /// The rows whose colour is the page's own: text, surfaces, lines and
    /// the accent. `fill`, `stroke` and a symbol's palette are artwork's,
    /// and caption outlines and shadows can contrast with video in either scheme.
    fn of(name: &str) -> Option<Paints> {
        let rows = match crate::style_names::lookup(name)? {
            AttrTarget::Styles(rows) => rows,
            AttrTarget::Shorthand => crate::shorthands::rows(name),
            _ => return None,
        };
        rows.iter().find_map(|row| match row {
            StyleId::TextColor | StyleId::CaretColor => Some(Paints::Text),
            StyleId::BackgroundColor => Some(Paints::Surface),
            StyleId::BorderColorTop
            | StyleId::BorderColorRight
            | StyleId::BorderColorBottom
            | StyleId::BorderColorLeft
            | StyleId::ColumnRuleColor
            | StyleId::TextDecorationColor => Some(Paints::Line),
            StyleId::AccentColor | StyleId::TintColor => Some(Paints::Accent),
            _ => None,
        })
    }

    fn repair(self) -> &'static str {
        match self {
            Paints::Text => "name a role (`-exact-label`, `-exact-secondary-label`, `AccentColor`) or leave it unsaid",
            Paints::Surface => "name a role (`-exact-secondary-grouped-background`, `-exact-fill`, `AccentColor`) or leave it unsaid",
            Paints::Line => "name a role (`-exact-separator`) or leave it unsaid",
            Paints::Accent => "name a role (`-exact-system-teal`) or write one `light-dark(light, dark)` pair",
        }
    }
}

/// Whether one value of a colour property is a literal colour, the same in
/// both schemes: a hex, `rgb()`, `hsl()`, a colour in its own space or a
/// named colour. `transparent` (any colour of no alpha), `currentColor`,
/// the roles (`-exact-label`, `CanvasText`, `AccentColor`), a
/// `light-dark()` pair and `-exact-platform-color()` are not.
fn literal_colour(value: &str) -> bool {
    if contrast::same_light_dark(value) {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    if let Some(open) = lower.find('(') {
        let colour = matches!(
            &lower[..open],
            "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color"
        );
        if !colour {
            return false;
        }
    }
    match exact_color::parse(&lower) {
        Some(exact_color::Parsed::Legacy(c, _)) => c.a > 0.0,
        Some(exact_color::Parsed::Wide(c)) => c.alpha > 0.0,
        _ => false,
    }
}

/// The literal colours in one string a colour property takes: each value
/// at the top level, where white space and commas outside parentheses
/// split them (`1px solid #ddd`), so `light-dark(#fff, #000)` is one.
fn literal_colours(text: &str, out: &mut Vec<String>) {
    let (mut depth, mut start) = (0usize, None);
    let mut take = |s: &str| {
        if literal_colour(s) && !out.iter().any(|c| c == s) {
            out.push(s.to_string());
        }
    };
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if (c.is_whitespace() || c == ',') && depth == 0 => {
                if let Some(s) = start.take() {
                    take(&text[s..i]);
                }
                continue;
            }
            _ => {}
        }
        start.get_or_insert(i);
    }
    if let Some(s) = start {
        take(&text[s..]);
    }
}

/// What the view's names may hold, as far as colour goes.
struct Leaves<'a> {
    fns: &'a [FnDecl],
    derives: &'a [Binding],
    /// The theme's entries, by every spelling a row names them (LLP 1095
    /// D4): a name is the colour it stands for.
    theme: Vec<(String, &'a str)>,
    /// The entries a row names: their colours are their declaration's to
    /// report, once, not each row's.
    named: std::cell::RefCell<Vec<String>>,
}

impl Leaves<'_> {
    /// The entry a theme name is, as declared, and the colour text it
    /// stands for: a name exactly, a role's spelling without case (LLP 1095
    /// D4).
    fn entry_named(&self, word: &str) -> Option<(&str, &str)> {
        self.theme
            .iter()
            .find(|(name, _)| {
                *name == word
                    || exact_kernel_style::style::roles::role(name).is_some()
                        && name.eq_ignore_ascii_case(word)
            })
            .map(|(name, value)| (name.as_str(), *value))
    }

    /// The literal colours in `text`. A colour's name that the theme declares too (`linen`) is
    /// refused at its declaration, so a use of it says no more.
    fn literals(&self, text: &str, out: &mut Vec<String>) {
        let mut found = Vec::new();
        literal_colours(text, &mut found);
        found.retain(|c| self.entry_named(c).is_none() && !out.contains(c));
        out.append(&mut found);
    }

    /// The literal colours `e` may be: its string leaves, through `?:`,
    /// `match`, a template's text, a `fn`'s body and a derive. A name the
    /// view binds, a state, a field or a call of the stdlib is given the
    /// benefit of the doubt. `depth` bounds the expansion.
    fn colours(&self, e: &Expr, locals: &[String], depth: u32, out: &mut Vec<String>) {
        match e {
            Expr::Str(text, _) => {
                self.literals(text, out);
                // A token's colours are its declaration's (LLP 1121 D3).
                for word in text.split(|c: char| c.is_whitespace() || c == ',') {
                    if let Some((name, _)) = self.entry_named(word) {
                        let mut named = self.named.borrow_mut();
                        if !named.iter().any(|n| n == name) {
                            named.push(name.to_string());
                        }
                    }
                }
            }
            Expr::Template(parts, _) => {
                for p in parts {
                    if let TemplatePart::Text(text) = p {
                        self.literals(text, out);
                    }
                }
            }
            Expr::Ternary(_, yes, no, _) => {
                self.colours(yes, locals, depth, out);
                self.colours(no, locals, depth, out);
            }
            Expr::Match {
                var, some, none, ..
            } => {
                let mut inner = locals.to_vec();
                inner.push(var.clone());
                self.colours(some, &inner, depth, out);
                self.colours(none, locals, depth, out);
            }
            Expr::Let { name, body, .. } => {
                let mut inner = locals.to_vec();
                inner.push(name.clone());
                self.colours(body, &inner, depth, out);
            }
            Expr::Typed(inner, _, _) | Expr::Some(inner, _) => {
                self.colours(inner, locals, depth, out)
            }
            Expr::Call(name, _, _) if depth > 0 => {
                if let Some(f) = self.fns.iter().find(|f| &f.name == name) {
                    let params: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
                    self.colours(&f.body, &params, depth - 1, out);
                }
            }
            Expr::Ident(name, _) if depth > 0 && !locals.contains(name) => {
                if let Some(d) = self.derives.iter().find(|d| &d.name == name) {
                    self.colours(&d.expr, &[], depth - 1, out);
                }
            }
            _ => {}
        }
    }
}

/// One attribute that sets a literal colour, or a token one colour in
/// every scheme, at its declaration.
struct Site {
    span: Span,
    name: String,
    paints: Paints,
    colours: Vec<String>,
    token: bool,
}

/// Every attribute of `attrs` that sets a literal colour on the page's own
/// rows, once a name.
fn colour_sites(attrs: &[Attr], leaves: &Leaves<'_>, locals: &[String], out: &mut Vec<Site>) {
    for (i, a) in attrs.iter().enumerate() {
        if attrs[i + 1..].iter().any(|b| b.name == a.name) {
            continue;
        }
        let Some(paints) = Paints::of(&a.name) else {
            continue;
        };
        let mut colours = Vec::new();
        leaves.colours(&a.value, locals, 4, &mut colours);
        if !colours.is_empty() {
            out.push(Site {
                span: a.span,
                name: a.name.clone(),
                paints,
                colours,
                token: false,
            });
        }
    }
}

/// The sites from `first` on stand on an accent fill: their white text is
/// kept (@ref LLP 1116.020 D7). White on the accent is a filled button's
/// label (Messages' bubble): the accent stays a fill in both schemes, and
/// `check` holds the pair to 3:1.
fn on_accent_fill(sites: &mut Vec<Site>, first: usize) {
    let kept: Vec<Site> = sites
        .drain(first..)
        .filter(|s| s.name != "color" || !s.colours.iter().all(|c| white(c)))
        .collect();
    sites.extend(kept);
}

/// Whether a literal colour (or degenerate `light-dark(white, #fff)`) is white.
fn white(c: &str) -> bool {
    if let Some((l, d)) = contrast::split_light_dark(c) {
        return white(l) && white(d);
    }
    let c = c.trim().to_ascii_lowercase().replace(' ', "");
    matches!(
        c.as_str(),
        "white" | "#fff" | "#ffff" | "#ffffff" | "#ffffffff" | "rgb(255,255,255)"
    )
}

/// `lower-colour-one-scheme`: a literal colour (a hex, `rgb()`, `hsl()`, a named
/// colour) on a colour property of the page, outside `light-dark()` (LLP 1116.002 D1).
/// It stays the same in dark mode while the platform's text and controls change: light
/// cards can end up under white text. The one authored colour is the accent, a role or
/// one `light-dark()` pair; the rest are roles or unsaid. It still fires when the app
/// forces a `color-scheme`, which is the app with no dark mode. Artwork (`fill`,
/// `stroke`, anything in an `svg`, a game's picture) is exempt. One line a node and
/// property, each short, so every site is named in one run; with more than one, a last
/// line says why and what the accent may be.
fn one_scheme(
    root: &Component,
    styles: &[StyleDecl],
    fns: &[FnDecl],
    theme: Option<&contract_syntax::ThemeDecl>,
    tokens: &Tokens,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    // A game (LLP 1046) reads its world through `exactSurface`: its HUD and
    // title screen are its art, over a world no scheme repaints.
    if root.resources.iter().any(|r| r.source == "exactSurface") {
        return;
    }
    let entries = theme.map_or(&[][..], |t| &t.entries[..]);
    let mut spelled = Vec::new();
    for e in entries {
        let Expr::Str(value, _) = &e.value else {
            continue;
        };
        spelled.push((e.name.clone(), value.as_str()));
        spelled.push((format!("-exact-{}", e.name), value.as_str()));
    }
    let leaves = Leaves {
        fns,
        derives: &root.derives,
        theme: spelled,
        named: Default::default(),
    };
    // A token's colour when it is one in light and dark, by any spelling.
    let one = |name: &str| {
        let bare = name.strip_prefix("-exact-").unwrap_or(name);
        tokens
            .one
            .iter()
            .find(|(n, ..)| n == name || n == bare)
            .map(|(_, c, _)| vec![c.clone()])
            .unwrap_or_default()
    };
    let mut sites = Vec::new();
    // An entry that replaces a role the page paints with no row naming it
    // (its text, its ground) is a site of its own.
    for e in entries {
        let role = exact_kernel_style::style::roles::role(&e.name)
            .or_else(|| exact_kernel_style::style::roles::role(&format!("-exact-{}", e.name)));
        let paints = match role
            .and_then(exact_kernel_style::style::roles::role_of)
            .map(|r| r.name)
        {
            Some("CanvasText" | "label" | "secondary-label" | "FieldText") => Paints::Text,
            Some(
                "Canvas"
                | "background"
                | "grouped-background"
                | "secondary-background"
                | "secondary-grouped-background"
                | "Field",
            ) => Paints::Surface,
            Some("separator" | "opaque-separator") => Paints::Line,
            _ => continue,
        };
        let colours = one(&e.name);
        if !colours.is_empty() {
            // A declaration: the token's repair, the mark or a pair.
            sites.push(Site {
                span: e.span,
                name: e.name.clone(),
                paints,
                colours,
                token: true,
            });
        }
    }
    for s in styles {
        let first = sites.len();
        colour_sites(&s.attrs, &leaves, &[], &mut sites);
        if width::last(&s.attrs.iter().collect::<Vec<_>>(), "background-color")
            .is_some_and(|fill| contrast::dark_accent_fill(&fill.value))
        {
            on_accent_fill(&mut sites, first);
        }
    }
    // Each node with whether the nearest fill over it (its own included)
    // can be the accent.
    let mut once = Once::new(repeats);
    let mut stack: Vec<(&Node, Vec<String>, bool)> = root
        .view
        .iter()
        .rev()
        .map(|n| (n, Vec::new(), false))
        .collect();
    while let Some((node, locals, on_accent)) = stack.pop() {
        let mut accent = on_accent;
        let mut locals = locals;
        match node {
            Node::Element { tag, .. } if tag == "svg" => continue,
            Node::Element { attrs, .. } => {
                // The fill its class gives it counts, as its own does.
                let rows = width::rows(attrs, styles).unwrap_or_else(|| attrs.iter().collect());
                let mut paired = false;
                if let Some(fill) = width::last(&rows, "background-color") {
                    accent = contrast::dark_accent_fill(&fill.value);
                    paired = width::last(&rows, "color")
                        .is_some_and(|label| contrast::paired_label(&label.value, &fill.value));
                }
                let first = sites.len();
                colour_sites(attrs, &leaves, &locals, &mut sites);
                if accent || paired {
                    on_accent_fill(&mut sites, first);
                }
            }
            // One arm cannot see the names of another; a name bound in any is the benefit of the
            // doubt in all.
            _ => {
                let bound = node
                    .scoped_child_lists()
                    .flat_map(|(_, binds)| binds.iter());
                locals.extend(bound.filter(|name| *name != "_").map(str::to_owned));
            }
        }
        for list in node.child_lists().rev() {
            if once.first(list, || (locals.clone(), accent)) {
                stack.extend(list.iter().rev().map(|n| (n, locals.clone(), accent)));
            }
        }
    }
    // A token a row names that is one colour in every scheme: one line, at
    // its declaration, however many rows name it (LLP 1121 D3).
    let named = leaves.named.borrow().clone();
    for e in entries {
        let spellings = [e.name.clone(), format!("-exact-{}", e.name)];
        if !named.iter().any(|n| spellings.contains(n)) {
            continue;
        }
        let colours = one(&e.name);
        if !colours.is_empty() {
            sites.push(Site {
                span: e.span,
                name: e.name.clone(),
                paints: Paints::Text,
                colours,
                token: true,
            });
        }
    }
    // A component used twice is inlined twice: one line for its source.
    let mut seen = BTreeSet::new();
    sites.retain(|s| {
        seen.insert((
            s.span.source_id,
            s.span.line,
            s.span.col,
            s.span.end_col,
            s.name.clone(),
        ))
    });
    let why = "Leave the accent unsaid (the platform's; a brand is an `app.forma`), or write it as a role or one `light-dark(light, dark)` pair on `accent-color`. For one colour on purpose, name an `app.forma` token such as `paper = #ffffff  scheme=fixed`. A forced `color-scheme` is no repair: the app then has no dark mode (docs/site/pages/styles.md)";
    // `#fff` on `color` stays; `#fff`, `#eee` on `background-color` stay.
    let shown = |s: &Site| {
        let mut shown: Vec<String> = s.colours.iter().take(3).map(|c| format!("`{c}`")).collect();
        if s.colours.len() > 3 {
            shown.push("…".into());
        }
        let stay = if s.colours.len() == 1 {
            "stays"
        } else {
            "stay"
        };
        format!("{} on `{}` {stay}", shown.join(", "), s.name)
    };
    // A token's line names it and both ways out (LLP 1121 D3).
    let mark = match tokens.design {
        true => "mark it `scheme=fixed` in the design if one colour is deliberate (an ink on a fixed fill, a ground under media)",
        false => "an inline `theme` cannot mark one deliberate: move it to `app.forma` and mark it `scheme=fixed`",
    };
    let token = |s: &Site| {
        // Marked only where it is one colour in every app mode.
        let every = tokens.one.iter().any(|(n, _, all)| *all && (*n == s.name));
        if !every {
            return format!(
                "`{}` is the same colour in light and dark in some app modes ({}): give it a `light-dark(light, dark)` pair in those (`scheme=fixed` is for a token one colour in every mode)",
                s.name,
                s.colours.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
            );
        }
        format!(
            "`{}` is the same colour in light and dark ({}): give it a `light-dark(light, dark)` pair, or {mark}",
            s.name,
            s.colours.iter().take(3).map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
        )
    };
    if let [s] = sites.as_slice() {
        if s.token {
            out.push(LowerError {
                id: "lower-colour-one-scheme",
                message: token(s),
                span: s.span,
            });
            return;
        }
        out.push(LowerError {
            id: "lower-colour-one-scheme",
            message: format!(
                "{} the same in dark mode while the platform's text and controls change: {}. {why}",
                shown(s),
                s.paints.repair()
            ),
            span: s.span,
        });
        return;
    }
    for s in &sites {
        out.push(LowerError {
            id: "lower-colour-one-scheme",
            message: match s.token {
                true => token(s),
                false => format!("{} the same in dark mode: {}", shown(s), s.paints.repair()),
            },
            span: s.span,
        });
    }
    // Every line a token's: their closer is a token's repair.
    if let Some(first) = sites.first().filter(|_| sites.iter().all(|s| s.token)) {
        out.push(LowerError {
            id: "lower-colour-one-scheme",
            message: format!(
                "these {} tokens are the same colour in light and dark: each line above says how to repair it",
                sites.len()
            ),
            span: first.span,
        });
        return;
    }
    if let Some(first) = sites.first() {
        out.push(LowerError {
            id: "lower-colour-one-scheme",
            message: format!(
                "these {} {}colours stay the same in dark mode while the platform's text and controls change, so a light card keeps its colour under the platform's white text: name a role for each{} or leave it unsaid. {why}",
                sites.len(),
                if sites.iter().any(|s| s.token) { "" } else { "literal " },
                if sites.iter().any(|s| s.token) {
                    " literal (each token's line says its own repair)"
                } else {
                    ""
                }
            ),
            span: first.span,
        });
    }
}
