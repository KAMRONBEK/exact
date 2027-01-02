//! Slice-B closed-interface framed component admission and helpers (`LLP 1243.002` D1/D4).
//!
//! Extends compiled-once components beyond pure display when `ComponentTier::Frames` is active:
//! - local `state` slots owned by `def.arm` (`component_def_frames.slots`)
//! - local `action` bodies writing local slots
//! - action props with a known signature (`component_def_frames.action_props` + `component_use_actions`)
//! - nested `Node::Use` DAGs up to depth 16
//! - `slot` / `Node::Children` (`component_slots` + `component_use_frames.slot_arm`)
//! - interactive controls (`button`, `link`, `input`, `scroll`) and inline `Node::WithStyle`

use crate::components::component_inputs;
use crate::components_empty::EmptyProps;
use crate::components_svg_tint as svg;
use contract_syntax::{Attr, Component, Expanded, Expr, Node, Span, Stmt};
use contract_types::{ComponentTypes, Ty, Types};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Tags allowed inside a Slice-B framed component body.
/// A `list` or a `scroll` passes [`framed_scroller`] instead.
const FRAMED_BODY_TAGS: &[&str] = &[
    "view", "column", "row", "text", "image", "hr", "progress", "button", "link", "input", "svg",
    "g", "path", "circle", "rect", "line", "polyline", "polygon",
];

/// Root tags allowed for a Slice-B framed component.
const FRAMED_ROOTS: &[&str] = &[
    "view", "column", "row", "text", "image", "svg", "progress", "button", "link", "list", "scroll",
];

pub(crate) fn is_scroller(tag: &str) -> bool {
    matches!(tag, "list" | "scroll")
}

pub(crate) const SVG_INNER_TAGS: &[&str] =
    &["g", "path", "circle", "rect", "line", "polyline", "polygon"];

/// Attributes whose lowering depends on enclosing placement or document-root rules.
const FRAMED_PLACED_ATTRS: &[&str] = &[
    "aria-actions",
    "aria-details",
    crate::menu_rows::INDICATOR,
    "-exact-menu-keys",
    "-exact-menu-remove",
    "contextTarget",
    "delete",
    "historyswipe",
    "listStyle",
    "navigate",
    crate::grouped::REQUIRES,
    "surface",
    "swipeLeading",
    "swipeTrailing",
    "wheel",
    "wrap-flow",
];

/// Lowering reads these roles only on the element itself. A tab, for example,
/// needs its enclosing tablist.
const FRAMED_ROLES: &[&str] = &[
    "img",
    "log",
    "none",
    "presentation",
    "progressbar",
    "radio",
    "radiogroup",
    "region",
    "separator",
];

fn status(a: &Attr) -> bool {
    a.name == "role" && matches!(&a.value, Expr::Str(role, _) if role == "status")
}

fn framed_placed(a: &Attr) -> bool {
    if a.name == "popover" {
        return !matches!(&a.value, Expr::Str(mode, _) if mode == "manual");
    }
    if a.name == "role" {
        return !status(a)
            && !style_results(&a.value)
                .all(|v| matches!(v, Expr::Str(r, _) if FRAMED_ROLES.contains(&r.as_str())));
    }
    crate::style_names::contains!(FRAMED_PLACED_ATTRS, a.name.as_str())
        || a.name.starts_with("navigation")
}

pub(crate) fn has_status(c: &Component) -> bool {
    Node::walk(&c.view).any(|n| {
        matches!(n, Node::Element { attrs, .. }
            if attrs.iter().any(status))
    })
}

/// Whether an element of `c` has a role that keeps `c` out of a frame.
pub(crate) fn placed_role(c: &Component) -> bool {
    Node::walk(&c.view).any(|n| {
        matches!(n, Node::Element { attrs, .. }
            if attrs.iter().any(|a| a.name == "role" && framed_placed(a)))
    })
}

pub(crate) fn native_look(a: &Attr) -> bool {
    matches!(
        a.name.as_str(),
        "-exact-return-presses" | crate::menus::BUTTON_ROLE
    ) || a.name == "appearance" && matches!(&a.value, Expr::Str(s, _) if s == "auto")
}

/// Refuse an element whose lowering reads what surrounds the component. `classes` names the
/// classes that give a button the native look, or is `None` when no class can be shared.
/// `modules` admits the tags of modules.
fn framed_element<'a>(
    tag: &str,
    attrs: &'a [Attr],
    (in_svg, classes, modules): (bool, Option<&BTreeSet<&str>>, bool),
) -> Result<(), (&'static str, Option<&'a Attr>)> {
    // Native buttons need the caller's header, popover or dialog context.
    let native = |a: &Attr| {
        native_look(a)
            || a.name == "class"
                && (a.value.walk()).any(|e| {
                    matches!(e, Expr::Ident(name, _)
                        if classes.is_some_and(|native| native.contains(name.as_str())))
                })
    };
    if tag == "button" {
        if let Some(a) = attrs.iter().find(|a| native(a)) {
            return Err(("native-button", Some(a)));
        }
    }
    if !(crate::style_names::contains!(FRAMED_BODY_TAGS, tag)
        || (modules && crate::is_module_tag(tag)))
        || (!in_svg && SVG_INNER_TAGS.contains(&tag))
        || (in_svg && tag != "svg" && !SVG_INNER_TAGS.contains(&tag))
    {
        return Err(("disallowed-body-tag", None));
    }
    if let Some(a) = attrs
        .iter()
        .find(|a| framed_placed(a) || (classes.is_none() && a.name == "class"))
    {
        return Err(("placed-or-ambient-attr", Some(a)));
    }
    Ok(())
}

/// Whether a shared body can hold a copy of `c`: each element could be in a shared body of
/// its own, apart from a literal role other than `tabpanel`, whose element waits for its tab.
/// A `strong` or `em` run reads only its parent's tag, which the body holds.
pub(crate) fn copyable(
    c: &Component,
    classes: Option<&BTreeSet<&str>>,
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    let in_svg = root_element_tag(&c.view) == Some("svg");
    let mut scrolls = false;
    let ok = Node::walk(&c.view).all(|n| match n {
        Node::Element { tag, attrs, .. } => {
            // `role="tabpanel"` links to an enclosing navigation/tab root and waits for its
            // tab (`routes/place.rs`), so it must never be copied into a shared body.
            if attrs
                .iter()
                .any(|a| a.name == "role" && matches!(&a.value, Expr::Str(r, _) if r == "tabpanel"))
            {
                return false;
            }
            if is_scroller(tag) && !in_svg {
                scrolls = true;
                if framed_scroller(attrs, styles, false).is_err() {
                    return false;
                }
            }
            let role = |a: &&Attr| a.name == "role" && matches!(&a.value, Expr::Str(..));
            let attrs: Vec<Attr> = attrs.iter().filter(|a| !role(a)).cloned().collect();
            let tag = match tag.as_str() {
                "strong" | "em" => "text",
                "scroll" if !in_svg => "view",
                tag => tag,
            };
            framed_element(tag, &attrs, (in_svg, classes, false)).is_ok()
        }
        // A request answers in the scope of its owner.
        Node::MatchArms { outcome, .. } => outcome.is_none(),
        Node::Empty(_) | Node::Section { .. } | Node::Slot { .. } | Node::Hole(_) => false,
        _ => true,
    });
    ok && (!scrolls || crate::scroll_bounds::bounded_anywhere(c, styles))
}

/// A shared body and its caller lower separately. Only the keyed retry carries
/// these defaults between them.
pub(crate) fn sets_inherited_style(
    tag: &str,
    attrs: &[Attr],
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    crate::attrs::sizing::sets_size(tag, attrs, styles)
        || crate::system_spacing::declaration(attrs).is_some()
}

/// Return whether the body needs a frame, and what each retained use must bind its bare
/// `action` props to. `ids` names components that declare an id directly or through a call,
/// `scrolled` that a scroller of the body can hold its `children`, and `placed` that the host can
/// read them at one place. `popover` keeps a part of a native popover in the body of its page.
pub(crate) fn framed_candidate<'a>(
    c: &'a Component,
    (types, ct): (&Types, &ComponentTypes),
    signatures: &AllSignatures<'a>,
    classes: Option<&BTreeSet<&str>>,
    styles: &BTreeMap<&str, &[Attr]>,
    (keyed, strict, scrolled, placed, popover, routed): (bool, bool, bool, bool, bool, bool),
    (tied, ids): (&BTreeSet<&str>, &BTreeSet<&str>),
    options: &crate::LowerOptions,
    mut detail: Option<&mut crate::components_costs::Detail>,
) -> Result<(bool, Signatures<'a>), &'static str> {
    let views = &options.declared_views;
    let untyped = match signatures.get(c.name.as_str()) {
        None => Signatures::new(),
        Some(Some(untyped)) => untyped.clone(),
        Some(None) => return Err("incomplete-types-or-impure-action"),
    };
    let actions = ct.actions.iter().chain(untyped.values());
    let props = ct.props.iter().filter_map(action_prop_params);
    if (actions.map(Vec::as_slice).chain(props)).any(Ty::list_action) {
        return Err("needs-list-row");
    }
    let action_props: BTreeMap<_, _> = component_inputs(c)
        .zip(&ct.props)
        .filter_map(|(p, ty)| {
            let name = p.name.as_str();
            let params = untyped.get(name).map(Vec::as_slice);
            Some((name, params.or(action_prop_params(ty))?.len()))
        })
        .collect();
    let props_ok = ct.props.iter().all(Ty::is_complete);
    let states_ok =
        ct.slots.iter().all(Ty::is_complete) && c.states.iter().all(|s| !c.persists(&s.name));
    let derives_ok = ct.derives.iter().all(Ty::is_complete);
    let is_tied = tied.contains(c.name.as_str());
    let actions_ok = ct
        .actions
        .iter()
        .all(|params| params.iter().all(Ty::is_complete))
        && c.actions.iter().all(|a| {
            a.effects()
                .iter()
                .all(|e| c.states.iter().any(|s| s.name == e.target))
                && framed_statements(&a.body, c, &action_props, is_tied, popover)
        });
    if !(props_ok && states_ok && derives_ok && actions_ok) {
        return Err("incomplete-types-or-impure-action");
    }
    // A forwarding component has one root while its callee keeps a frame.
    let Some(root_tag) = root_element_tag(&c.view)
        .or_else(|| matches!(c.view.as_slice(), [Node::Use { .. }]).then_some("use"))
    else {
        if let (Some(trace), Some(node)) = (detail.as_deref_mut(), c.view.first()) {
            trace.block(&c.name, trace.at("view", "root", node.span()));
        }
        return Err("disallowed-view-root");
    };
    let svg_root = root_tag == "svg";
    let icon = crate::components_drawings::drawings(c).is_some();
    let mut saw_framed_feature =
        !c.states.is_empty() || !c.actions.is_empty() || !action_props.is_empty();

    if popover && has_status(c) {
        return Err("popover-part");
    }
    let web = options.web_target.then_some(routed);
    // The sheet of a grouped list lowers these tags as plain boxes.
    let in_sheet = |n: &&Node| matches!(n, Node::Element { tag, .. } if matches!(tag.as_str(), "section" | "header" | "footer"));
    let sheet: BTreeSet<*const Node> = Node::walk(&c.view)
        .filter_map(|n| match n {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } if !popover && grouped_list(c, tag, attrs, children, web) => Some(children),
            _ => None,
        })
        .flat_map(|sections| Node::walk(sections).filter(in_sheet))
        .map(std::ptr::from_ref)
        .collect();
    let mut scrolls = false;
    let mut placed_views = false;
    let mut pending: Vec<_> = c.view.iter().rev().map(|n| (n, svg_root)).collect();
    while let Some((n, mut in_svg)) = pending.pop() {
        let mut element = |tag: &str, attrs: &[Attr], context| {
            framed_element(tag, attrs, context).map_err(|(reason, attr)| {
                if let Some(trace) = detail.as_deref_mut() {
                    if let Some(attr) = attr {
                        trace.attribute(&c.name, attr);
                    } else {
                        trace.block(&c.name, trace.at("element", tag, n.span()));
                    }
                }
                reason
            })
        };
        match n {
            Node::When { .. } | Node::Match { .. } | Node::Each { .. } if svg_root && !icon => {
                return Err("conditional-svg");
            }
            Node::MatchArms { .. } if in_svg => return Err("conditional-svg"),
            // A request answers in the scope of its owner.
            Node::MatchArms { outcome: None, .. } => {}
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                let holds = || Node::walk(children).any(|n| matches!(n, Node::Children { .. }));
                // The merged label includes text that only the caller has.
                let merges =
                    |a: &Attr| a.name == "a11y-merge" && !matches!(a.value, Expr::Bool(false, _));
                if attrs.iter().any(merges) && holds() {
                    return Err("merged-children");
                }
                // Only the caller can tell whether they are runs.
                if tag == "text" && holds() {
                    return Err("paragraph-children");
                }
                if strict && sets_inherited_style(tag, attrs, styles) && holds() {
                    return Err("styled-children");
                }
                // Call-sized boxes around `children` only affect `scroll` bounds; per-call-site
                // admission (`Scrolled::in_sized_box`) keeps any call
                // whose `children` hold a `scroll` inline while allowing scroll-free callers
                // (e.g. ButtonCore, CardSurface, FieldLabel) to share a frame.
                saw_framed_feature |= matches!(tag.as_str(), "button" | "link" | "input");
                if is_scroller(tag) && !in_svg {
                    let grouped = !popover && grouped_list(c, tag, attrs, children, web);
                    framed_scroller(attrs, styles, grouped)?;
                    if crate::collection::is_virtual_list(tag, attrs) && holds() {
                        crate::components_slots::check_window(c, attrs, children)?;
                    }
                    if holds() && !(scrolled && plain_scroller(attrs)) {
                        return Err("scrolled-children");
                    }
                    let plain = |a: &&Attr| a.name != "listStyle";
                    let attrs: Vec<Attr> = attrs.iter().filter(plain).cloned().collect();
                    element("view", &attrs, (false, classes, keyed))?;
                    scrolls = true;
                } else if sheet.contains(&std::ptr::from_ref(n)) {
                    element("view", attrs, (false, classes, keyed))?;
                } else {
                    let declared = views.contains_key(tag);
                    placed_views |= declared;
                    element(tag, attrs, (in_svg, classes, keyed || declared))?;
                }
                if tag == "svg" && !in_svg {
                    if svg::is_fixed_drawing(attrs, children) {
                        continue;
                    }
                    // Native hosts bake the drawing before a call supplies its arguments.
                    if !options.web_target || svg::has_id(attrs, children, ids) {
                        return Err("computed-svg");
                    }
                    in_svg = true;
                }
            }
            // The caller lowers `children` without the body's `with style`.
            Node::WithStyle { body, .. }
                if strict
                    && Node::walk(body)
                        .any(|n| matches!(n, Node::Children { .. } | Node::Slot { .. })) =>
            {
                return Err("styled-children")
            }
            Node::Use { children, .. } if Node::has_local_id_calls(children) => {
                return Err("slot-local-id")
            }
            // The caller lowers `children`, and shapes need the `svg` around them.
            Node::Children { .. } if in_svg => return Err("svg-children"),
            Node::Children { .. } if !placed => return Err("scrolled-children"),
            Node::Use { .. } | Node::Children { .. } | Node::WithStyle { .. } => {
                saw_framed_feature = true;
            }
            Node::MatchArms { .. }
            | Node::Empty(_)
            | Node::Section { .. }
            | Node::Slot { .. }
            | Node::Hole(_) => return Err("disallowed-body-node"),
            _ => {}
        }
        for children in n.child_lists().into_iter().rev() {
            pending.extend(children.iter().rev().map(|n| (n, in_svg)));
        }
    }
    if placed_views && !keyed && !crate::native_typed::views_fit(c, ct, types, views) {
        return Err("literal-input");
    }
    if scrolls && tied.contains(c.name.as_str()) {
        return Err("tied-id");
    }
    if scrolls && !crate::scroll_bounds::bounded_anywhere(c, styles) {
        return Err("scroll-without-bound");
    }
    Ok((saw_framed_feature || scrolls || placed_views, untyped))
}

/// Whether a shared body can hold the grouped list `tag`: with sections of its own that [`settled`]
/// admits, or around the `children` of a call, which lower there by the style of the list. `web` says
/// whether a web app has routes.
fn grouped_list(
    c: &Component,
    tag: &str,
    attrs: &[Attr],
    children: &[Node],
    web: Option<bool>,
) -> bool {
    let Ok(Some(look)) = crate::grouped::looks(tag, attrs) else {
        return false;
    };
    // The background of a route depends on whether the list scrolls.
    if look.sidebar
        || attrs
            .iter()
            .any(|a| a.name.starts_with("overflow") && !literal(a))
    {
        return false;
    }
    if matches!(children, [Node::Children { .. }]) {
        // A `compact` list reads its first section, a class can hide the style of the list, and the
        // items take their roles from the list.
        let reads = ["class", "role", crate::grouped::CARD_INSET];
        return !look.compact && !attrs.iter().any(|a| reads.contains(&a.name.as_str()));
    }
    // A page without routes holds the sections of a copy as HTML, where a shared body needs a script
    // of several kilobytes. In a route both are a script, but rows of text alone are too short to
    // repay a body.
    let texts = |section: &Node| matches!(section, Node::Element { children, .. } if children.iter().all(whole_text));
    // A header in a loop, or with an `id` of its author, keeps the id that it has in a copy.
    let repeated = |n: &Node| matches!(n, Node::Each { body, .. } if Node::walk(body).any(|n| matches!(n, Node::Element { tag, .. } if tag == "header")));
    web.is_none_or(|routed| {
        routed != children.iter().all(texts)
            && !Node::walk(children).any(repeated)
            && !crate::components_slots::names_header(children)
    }) && settled(c, children, 0)
}

/// Whether a row is a `text` with its words alone.
fn whole_text(row: &Node) -> bool {
    matches!(row, Node::Element { tag, children, .. } if tag == "text" && children.is_empty())
}

fn literal(a: &Attr) -> bool {
    matches!(a.value, Expr::Str(..) | Expr::Number(..) | Expr::Bool(..))
}

/// Whether the sheet of a grouped list finds in `nodes` what it finds in a copy, where the values
/// of the caller replace the props: a condition reads states alone, and only text, an action, an
/// address or a test name is computed.
/// `depth` counts the elements between `nodes` and the list.
fn settled(c: &Component, nodes: &[Node], depth: usize) -> bool {
    const ROWS: [&str; 11] = [
        "header", "footer", "row", "column", "view", "box", "text", "span", "image", "button",
        "link",
    ];
    nodes.iter().all(|n| match n {
        Node::Element {
            tag,
            attrs,
            positional,
            children,
            ..
        } => {
            let computed = |a: &Attr| matches!(a.name.as_str(), "press" | "href" | "testId");
            let known = match depth {
                0 => tag == "section",
                _ => ROWS.contains(&tag.as_str()),
            };
            known
                && attrs.iter().all(|a| literal(a) || computed(a))
                && (tag != "image" || positional.iter().all(|e| matches!(e, Expr::Str(..))))
                && settled(c, children, depth + 1)
        }
        Node::When {
            cond,
            then,
            otherwise,
            ..
        } => {
            let names = crate::components_styles::free_names(cond);
            (names.iter()).all(|name| c.states.iter().any(|state| state.name == *name))
                && settled(c, then, depth)
                && settled(c, otherwise, depth)
        }
        Node::Each { body, .. } => settled(c, body, depth),
        _ => false,
    })
}

fn framed_scroller(
    attrs: &[Attr],
    styles: &BTreeMap<&str, &[Attr]>,
    grouped: bool,
) -> Result<(), &'static str> {
    let reads = |a: &Attr| match a.name.as_str() {
        "listStyle" => !grouped && !matches!(&a.value, Expr::Str(style, _) if style == "none"),
        "virtualized" if matches!(a.value, Expr::Bool(true, _)) => !ends(attrs, styles),
        "virtualized" | "document" => !matches!(a.value, Expr::Bool(false, _)),
        "appearance" | "bind" | "refresh" => true,
        name => name.starts_with("reorder"),
    };
    let placed = attrs.iter().any(reads);
    (!placed).then_some(()).ok_or("placed-scroller")
}

/// Whether a virtualized list is a scrollport of its own wherever a call puts it. The parent can
/// give it its size, which only layout reads. [`StyleCheckKind::ScrollLimit`] checks the heights
/// that the calls supply.
///
/// [`StyleCheckKind::ScrollLimit`]: crate::components_inputs::StyleCheckKind::ScrollLimit
fn ends(attrs: &[Attr], styles: &BTreeMap<&str, &[Attr]>) -> bool {
    use crate::scroll_bounds::{flex_bounds, has_height_limit, limits_height};
    let Ok(class) = crate::class::rows(attrs, &|name| styles.get(name).copied(), &[]) else {
        return false;
    };
    let mut rows = class.map_or_else(Vec::new, |(_, rows)| rows);
    rows.extend_from_slice(attrs);
    let attrs = rows.as_slice();
    let height = attrs.iter().rfind(|a| a.name == "height").map(|a| &a.value);
    if crate::collection::row_list(attrs) {
        return matches!(height, Some(Expr::Number(n, _)) if *n > 0.);
    }
    let literal = |a: &Attr| matches!(a.value, Expr::Str(..) | Expr::Number(..));
    let sizes = |a: &&Attr| {
        a.name.starts_with("flex") || matches!(a.name.as_str(), "max-height" | "min-height")
    };
    height.is_some_and(limits_height)
        || attrs.iter().filter(sizes).all(literal)
            && (flex_bounds(attrs) || has_height_limit(attrs.iter()))
}

/// Whether a scroller lowers alike whatever it holds. A zoom, a swipe and a clip margin read the
/// elements directly inside it.
pub(crate) fn plain_scroller(attrs: &[Attr]) -> bool {
    !attrs.iter().any(|a| {
        matches!(
            a.name.as_str(),
            "-exact-max-zoom" | "-exact-scroll-clip-margin"
        ) || a.name.starts_with("swipe")
    })
}

/// For two web calls the factory for a manual panel or its controls costs more than the copies.
pub(crate) fn panel_parts(file: &contract_syntax::File) -> BTreeSet<&str> {
    crate::components_admit_sites::holding(&file.components, |c| {
        c.actions.iter().any(|a| {
            contract_syntax::inline::any_command(&a.body, &|name, _| {
                matches!(name, "showPopover" | "hidePopover")
            })
        }) || Node::walk(&c.view).any(|n| {
            crate::components_admit_sites::attrs_of(n).any(|a| match a.name.as_str() {
                "popover" => matches!(&a.value, Expr::Str(v, _) if v == "manual"),
                "popovertarget" => true,
                "command" => matches!(&a.value, Expr::Str(v, _) if v.ends_with("-popover")),
                _ => false,
            })
        })
    })
}

/// The calls that a shared body needs, where `nested` tells that another shared body calls it.
/// An `if` at the root adds a region to the body, and an app that shares nothing else links the
/// engine's component code for it, so a few small calls do not repay it.
pub(crate) fn min_uses(c: &Component, nested: bool) -> usize {
    match root_element_tag(&c.view) {
        Some("if") => 4,
        _ if nested => 1,
        _ => 2,
    }
}

/// The components with an `image` at their root, also in an arm of a root `if` or through the
/// component that is their root.
pub(crate) fn image_roots(components: &[Component]) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    loop {
        let more: Vec<_> = (components.iter())
            .filter(|c| {
                !found.contains(c.name.as_str())
                    && find_root(&c.view, &|n| match n {
                        Node::Element { tag, .. } => tag == "image",
                        Node::Use { name, .. } => found.contains(name.as_str()),
                        _ => false,
                    })
                    .is_some()
            })
            .map(|c| c.name.as_str())
            .collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// A root choice and a style scope pass the caller's placement on to their children.
fn find_root<'a>(view: &'a [Node], test: &impl Fn(&Node) -> bool) -> Option<&'a Node> {
    match view {
        [Node::WithStyle { body, .. }] => find_root(body, test),
        [node @ (Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. })] => {
            (node.child_lists().into_iter()).find_map(|arm| find_root(arm, test))
        }
        [node] if test(node) => Some(node),
        _ => None,
    }
}

pub(crate) fn forwards_root(c: &Component) -> bool {
    find_root(&c.view, &|n| matches!(n, Node::Use { .. })).is_some()
}

fn root_element_tag(view: &[Node]) -> Option<&str> {
    if view.len() != 1 {
        return None;
    }
    match &view[0] {
        Node::Element { tag, .. }
            if FRAMED_ROOTS.contains(&tag.as_str()) || crate::is_module_tag(tag) =>
        {
            Some(tag.as_str())
        }
        Node::WithStyle { body, .. } => root_element_tag(body),
        // Each arm mounts one root or none, in the region that takes the place of the root.
        node @ (Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. })
            if node.child_lists().into_iter().all(|arm| {
                matches!(arm, [] | [Node::Use { .. }])
                    || root_element_tag(arm).is_some_and(|tag| tag != "svg")
            }) =>
        {
            Some("if")
        }
        _ => None,
    }
}

fn framed_statements(
    stmts: &[Stmt],
    c: &Component,
    action_props: &BTreeMap<&str, usize>,
    is_tied: bool,
    popover: bool,
) -> bool {
    let allowed = |s: &[Stmt]| framed_statements(s, c, action_props, is_tied, popover);
    let authored_bare = |name: &str| {
        component_inputs(c)
            .find(|p| p.name == name)
            .is_some_and(|p| matches!(p.ty, Some(contract_syntax::TypeExpr::Action(None, _))))
    };
    stmts.iter().all(|s| match s {
        Stmt::Assign { .. } | Stmt::Let { .. } => true,
        Stmt::Command { name, args, .. } => match name.as_str() {
            // Bare focus() brings a window forward; blur() and blur(id) both act on the active field.
            "blur" => args.len() <= 1,
            "preventDefault" | "stopPropagation" => !popover && args.is_empty(),
            "copyText" => !popover && args.len() == 1,
            "showPopover" | "hidePopover" => {
                !popover && (args.len() == 1 || name == "showPopover" && args.len() == 2)
            }
            // A keyed seek needs the expanded list, and a completion needs its owning action.
            "scrollIntoView" => {
                !popover
                    && crate::expr::command_then(args).is_none()
                    && args
                        .iter()
                        .filter(|e| !matches!(e, Expr::NamedArg(..)))
                        .count()
                        == 1
            }
            "focus" | "selectText" => args.len() == 1,
            "setSelectionRange" => {
                matches!(args.len(), 3 | 4) && crate::expr::command_then(args).is_none()
            }
            name => {
                !contract_syntax::HOST_COMMANDS.contains(&name)
                    && ((action_props.get(name) == Some(&args.len())
                        && !(is_tied && !args.is_empty() && authored_bare(name)))
                        || c.actions.iter().any(|a| a.name == name))
            }
        },
        Stmt::If {
            then, otherwise, ..
        } => allowed(then) && allowed(otherwise),
        Stmt::Match { some, none, .. } => allowed(&some.1) && allowed(none),
        Stmt::MatchArms { arms, .. } => arms.iter().all(|a| allowed(&a.body)),
        _ => false,
    })
}

/// Whether `c` has any `Node::Children` slot yield site.
pub(crate) fn has_children_slot(c: &Component) -> bool {
    Node::walk(&c.view).any(|n| matches!(n, Node::Children { .. }))
}

/// The components that draw their `children` at more than one place. One that draws a named
/// slot is never shared ([`framed_candidate`]).
pub(crate) fn draw_children_twice(components: &[Component]) -> BTreeSet<&str> {
    let repeats = |c: &&Component| {
        let mut drawn = Node::walk(&c.view).filter(|n| matches!(n, Node::Children { .. }));
        drawn.nth(1).is_some()
    };
    let names = components.iter().filter(repeats).map(|c| c.name.as_str());
    names.collect()
}

/// Collect all `Node::Use` target component names referenced directly inside `c`'s view.
pub(crate) fn direct_use_targets(c: &Component) -> Vec<&str> {
    let mut out = Vec::new();
    for n in Node::walk(&c.view) {
        if let Node::Use { name, .. } = n {
            out.push(name.as_str());
        }
    }
    out
}

/// The calls that supply the root element of a page in the expanded `view`, by name and place.
/// A call with a key supplies none: it keeps its own frame.
pub(crate) fn page_calls<'a>(view: &'a [Node], router: &str) -> Vec<(&'a str, Span)> {
    let pages = Node::walk(view).filter_map(|n| match n {
        Node::Each { list, body, .. } if crate::routes::is_stack_list(list, router) => Some(body),
        _ => None,
    });
    let mut pending: Vec<_> = pages.flatten().collect();
    let mut calls = Vec::new();
    while let Some(node) = pending.pop() {
        match node {
            Node::Use { name, span, .. } => calls.push((name.as_str(), *span)),
            Node::Element { .. } | Node::Each { .. } => {}
            _ => pending.extend(node.child_lists().flatten()),
        }
    }
    calls
}

/// A shared body passes the enclosing condition on to its own calls.
pub(crate) fn grouped_calls<'a>(
    root: &'a Component,
    components: &BTreeMap<&'a str, (usize, &'a Component)>,
    native: bool,
) -> BTreeSet<&'a str> {
    use crate::fieldset;

    // Shared definitions form an acyclic graph of depth at most 16. Visit
    // every nested call even when the caller itself already needs the input.
    fn visit<'a>(
        nodes: &'a [Node],
        components: &BTreeMap<&'a str, (usize, &'a Component)>,
        native: bool,
        reads: &mut BTreeMap<&'a str, bool>,
    ) -> bool {
        let mut needed = false;
        for n in Node::walk(nodes) {
            match n {
                Node::Element { .. } => needed |= fieldset::may_read_group(n, native),
                Node::Use { name, .. } => {
                    let Some((_, c)) = components.get(name.as_str()) else {
                        continue;
                    };
                    let needs = reads.get(name.as_str()).copied().unwrap_or_else(|| {
                        let child = visit(&c.view, components, native, reads);
                        reads.insert(name, child);
                        child
                    });
                    needed |= needs;
                }
                _ => {}
            }
        }
        needed
    }

    let mut reads = BTreeMap::new();
    for n in Node::walk(&root.view) {
        let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = n
        else {
            continue;
        };
        if tag == "fieldset" && attrs.iter().any(|a| a.name == "disabled") {
            for (child, grouped) in fieldset::grouped(children, true) {
                if grouped {
                    visit(std::slice::from_ref(child), components, native, &mut reads);
                }
            }
        }
    }
    reads
        .into_iter()
        .filter_map(|(name, used)| used.then_some(name))
        .collect()
}

/// Filter `keep` to a valid acyclic DAG of depth <= 16.
///
/// A kept component may reference either:
/// - another component in `keep` whose inputs the body can supply, or
/// - a stateless, pure-display, slot-free component NOT in `keep` (e.g., a conditional `<svg>`
///   icon like `Icon`), which `expand_selective_sites` selectively inlines into the kept
///   component's body before lowering.
///   `copied` names the ones whose inputs and elements lower alike there.
pub(crate) fn prune_nested_dag(
    file: &contract_syntax::File,
    keep: &mut BTreeSet<String>,
    copied: &BTreeSet<&str>,
    mut detail: Option<&mut crate::components_costs::Detail>,
) -> EmptyProps {
    let by_name: BTreeMap<&str, &Component> = file
        .components
        .iter()
        .skip(1)
        .map(|c| (c.name.as_str(), c))
        .collect();
    let inlineable_pure_child = |name: &str| -> bool {
        let Some(&c) = by_name.get(name) else {
            return false;
        };
        c.states.is_empty()
            && c.actions.is_empty()
            && c.frame_blocker().is_none()
            && c.tasks.is_empty()
            && c.injects.is_empty()
            && direct_use_targets(c).is_empty()
            && !has_children_slot(c)
            && copied.contains(name)
    };
    // 1. Fixpoint: drop any component whose body contains a `Node::Use` that is neither in `keep`
    //    nor a self-contained stateless helper safe to inline into the def body.
    let guards = loop {
        let mut drop_list = Vec::new();
        let mut guards = EmptyProps::new();
        for name in keep.iter() {
            let Some(&c) = by_name.get(name.as_str()) else {
                drop_list.push(name.clone());
                continue;
            };
            let unkept = |n: &Node| match n {
                Node::Use {
                    name: target, args, ..
                } => {
                    !keep.contains(target)
                        && (has_children_slot(c)
                            || !inlineable_pure_child(target)
                            || by_name.get(target.as_str()).is_some_and(|child| {
                                svg::has_inline_unproved_svg_tint(file, child, args)
                            }))
                }
                _ => false,
            };
            // A copied drawing would become a direct SVG arm, which root_element_tag excludes.
            let drawing = if root_element_tag(&c.view) == Some("if") {
                find_root(&c.view, &|node| match node {
                    Node::Use { name, .. } if !keep.contains(name) => by_name
                        .get(name.as_str())
                        .is_some_and(|child| root_element_tag(&child.view) == Some("svg")),
                    _ => false,
                })
            } else {
                None
            };
            match drawing.map_or_else(|| crate::components_empty::guards_of(c, &unkept), Err) {
                Err(node) => {
                    if let (
                        Some(trace),
                        Node::Use {
                            name: child, span, ..
                        },
                    ) = (detail.as_deref_mut(), node)
                    {
                        let at = trace.at("child", child, *span);
                        trace.block(name, at);
                    }
                    drop_list.push(name.clone());
                }
                Ok(props) if props.is_empty() => {}
                Ok(props) => {
                    guards.insert(name.clone(), props);
                }
            }
        }
        if drop_list.is_empty() {
            break guards;
        }
        for name in drop_list {
            keep.remove(&name);
        }
    };
    // 2. Drop cycles or DAG chains deeper than 16.
    let names: Vec<String> = keep.iter().cloned().collect();
    let mut color: BTreeMap<&str, u8> = BTreeMap::new();
    let mut depth: BTreeMap<&str, usize> = BTreeMap::new();
    let mut bad = BTreeSet::new();
    fn visit<'a>(
        u: &'a str,
        by_name: &BTreeMap<&'a str, &'a Component>,
        keep: &BTreeSet<String>,
        color: &mut BTreeMap<&'a str, u8>,
        depth: &mut BTreeMap<&'a str, usize>,
        bad: &mut BTreeSet<String>,
        detail: &mut Option<&mut crate::components_costs::Detail>,
    ) -> Option<usize> {
        match color.get(u).copied().unwrap_or(0) {
            1 => {
                bad.insert(u.to_owned());
                return None;
            }
            2 => return depth.get(u).copied(),
            _ => {}
        }
        color.insert(u, 1);
        let mut best = 1usize;
        if let Some(&c) = by_name.get(u) {
            for child in Node::walk(&c.view) {
                let Node::Use { name, span, .. } = child else {
                    continue;
                };
                let v = name.as_str();
                if !keep.contains(v) {
                    continue;
                }
                match visit(v, by_name, keep, color, depth, bad, detail) {
                    Some(d) if d + 1 <= 16 => best = best.max(d + 1),
                    depth => {
                        if let Some(trace) = detail.as_deref_mut() {
                            let mut at = trace.at("child", v, *span);
                            if depth.is_some() {
                                at["reason"] = "depth-limit".into();
                            }
                            trace.block(u, at);
                        }
                        bad.insert(u.to_owned());
                        color.insert(u, 2);
                        return None;
                    }
                }
            }
        }
        color.insert(u, 2);
        depth.insert(u, best);
        Some(best)
    }
    for name in &names {
        let _ = visit(
            name.as_str(),
            &by_name,
            keep,
            &mut color,
            &mut depth,
            &mut bad,
            &mut detail,
        );
    }
    if !bad.is_empty() {
        for name in bad {
            keep.remove(&name);
        }
        // Re-prune dependents of dropped nodes.
        return prune_nested_dag(file, keep, copied, detail);
    }
    crate::components_empty::forward(file, keep, guards)
}

/// Resolve an action-prop argument expression (`actionName` or `actionName(arg0, arg1, ...)`)
/// into `(action_name, curried_arg_exprs)`.
pub(crate) fn split_action_arg(expr: &Expr) -> Option<(&str, &[Expr])> {
    match expr {
        Expr::Ident(name, _) => Some((name.as_str(), &[])),
        Expr::Call(name, args, _) => Some((name.as_str(), args.as_slice())),
        _ => None,
    }
}

/// Collect identifiers read by `c`'s states, derives, actions, and view (including action-prop
/// references inside handler attributes) so `component_reads` retains every needed prop and derive.
pub(crate) fn extra_framed_reads<'a>(
    c: &'a Component,
    web_target: bool,
    names: &mut BTreeSet<&'a str>,
) {
    for s in &c.states {
        collect_expr_idents(&s.expr, names);
    }
    for a in &c.actions {
        collect_stmt_idents(&a.body, names);
    }
    // A task's gate, key and delay run in the instance's frame (`component_def_timers`).
    for t in &c.tasks {
        for e in [t.gate.as_ref(), t.key.as_ref(), Some(&t.timer.0)]
            .into_iter()
            .flatten()
        {
            collect_expr_idents(e, names);
        }
    }
    // Handler attributes on elements (e.g. `press=open(card.handle)`) and `Node::Use` args.
    // Use `attribute_values` so style-name references like `class=unused` are never misread
    // as value-prop reads (`a_class_name_is_not_a_read_of_the_same_named_prop`).
    for n in Node::walk(&c.view) {
        match n {
            Node::Element { tag, attrs, .. } => {
                for a in attrs {
                    if !web_target && crate::dataset::custom(tag, &a.name) {
                        continue;
                    }
                    for value in contract_syntax::inline::attribute_values(a) {
                        collect_expr_idents(value, names);
                    }
                    if contract_analyze::is_handler(&a.name, &a.value) {
                        collect_expr_idents(&a.value, names);
                    }
                }
            }
            Node::Use { args, .. } => {
                for a in args {
                    collect_expr_idents(&a.value, names);
                }
            }
            Node::WithStyle { attrs, .. } => {
                for a in attrs {
                    for value in contract_syntax::inline::attribute_values(a) {
                        collect_expr_idents(value, names);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn collect_expr_idents<'a>(e: &'a Expr, names: &mut BTreeSet<&'a str>) {
    for node in e.walk() {
        match node {
            Expr::Ident(n, _) => {
                names.insert(n.as_str());
            }
            Expr::Call(n, _, _) => {
                names.insert(n.as_str());
            }
            _ => {}
        }
    }
}

pub(crate) fn collect_stmt_idents<'a>(stmts: &'a [Stmt], names: &mut BTreeSet<&'a str>) {
    for s in stmts {
        for expr in s.exprs() {
            collect_expr_idents(expr, names);
        }
        match s {
            Stmt::If {
                then, otherwise, ..
            } => {
                collect_stmt_idents(then, names);
                collect_stmt_idents(otherwise, names);
            }
            Stmt::Match { some, none, .. } => {
                collect_stmt_idents(&some.1, names);
                collect_stmt_idents(none, names);
            }
            Stmt::MatchArms { arms, .. } => {
                for arm in arms {
                    collect_stmt_idents(&arm.body, names);
                }
            }
            // Each action's own declaration accounts for its body.
            Stmt::Call { .. }
            | Stmt::Command { .. }
            | Stmt::Send { .. }
            | Stmt::Assign { .. }
            | Stmt::Let { .. }
            | Stmt::Refresh { .. }
            | Stmt::More { .. }
            | Stmt::Retry { .. } => {}
        }
    }
}

/// Count reachable calls without expanding slot fills. A keyed call and its
/// descendants can need frames even when the file contains only one call.
pub(crate) fn reachable_component_uses(
    file: &contract_syntax::File,
) -> (BTreeMap<&str, usize>, BTreeSet<&str>) {
    let by_name: BTreeMap<&str, &Component> = file
        .components
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let mut visited = BTreeSet::new();
    let mut stack: Vec<&str> = file
        .components
        .first()
        .map(|c| vec![c.name.as_str()])
        .unwrap_or_default();
    if let Some(routes) = &file.routes {
        stack.extend(routes.components().map(|(name, _)| name));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut pending = Vec::new();
    while let Some(name) = stack.pop() {
        if !visited.insert(name) {
            continue;
        }
        let Some(&c) = by_name.get(name) else {
            continue;
        };
        for target in direct_use_targets(c) {
            *counts.entry(target).or_default() += 1;
            stack.push(target);
        }
        for node in Node::walk(&c.view).filter(|n| n.is_keyed_use()) {
            for child in Node::walk(std::slice::from_ref(node)) {
                if let Node::Use { name, .. } = child {
                    pending.push(name.as_str());
                }
            }
        }
    }
    let mut keyed = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if keyed.insert(name) {
            if let Some(c) = by_name.get(name) {
                pending.extend(direct_use_targets(c));
            }
        }
    }
    (counts, keyed)
}

/// Link each selectively inlined use to the same child of the same checked
/// instance. Retaining a use can remove a whole subtree from the traversal. Where the places
/// differ in number, each one in `selected` can be any of those in `full`: one fill serves each
/// place of a component, pruning can omit a use in one copy of a fill, and places that share an
/// instance in `full` ([`Expanded::repeats`]) each have their own in `selected`.
pub(crate) fn checked_instances(full: &Expanded, selected: &Expanded) -> Vec<Vec<usize>> {
    /// Every instance but the root with its parent and its call there, in the order of these.
    fn calls(ex: &Expanded) -> Vec<((usize, &str, Span), usize)> {
        let sites = ex.instances.iter().enumerate().skip(1);
        let mut calls: Vec<_> = sites
            .filter_map(|(i, site)| {
                let parent = site.parent? as usize;
                Some(((parent, site.component.as_str(), site.call), i))
            })
            .collect();
        calls.sort_unstable();
        calls
    }

    let checked = calls(full);
    let made = |call: (usize, &str, Span)| {
        let rest = &checked[checked.partition_point(|(at, _)| *at < call)..];
        let end = rest.partition_point(|(at, _)| *at == call);
        rest[..end].iter().map(|&(_, i)| i)
    };
    let mut corresponding = vec![Vec::new(); selected.instances.len()];
    corresponding[0].push(0);
    for siblings in calls(selected).chunk_by(|(a, _), (b, _)| a == b) {
        let (parent, component, call) = siblings[0].0;
        let parents = &corresponding[parent];
        let made = |at| made((at, component, call));
        let originals: Vec<usize> = parents.iter().flat_map(|&at| made(at)).collect();
        // Compare the number of places per parent. A retained loop
        // can represent both outlets of a window, including all its descendants.
        let kept: usize = (siblings.iter())
            .map(|&(_, child)| selected.times(child))
            .sum();
        let complete = !parents.is_empty()
            && parents.iter().all(|&at| {
                let places: usize = made(at).map(|child| full.times(child)).sum();
                places * selected.times(parent) == kept * full.times(at)
            });
        let paired = complete && parents.len() == 1 && siblings.len() == originals.len();
        for (i, &(_, child)) in siblings.iter().enumerate() {
            if paired {
                corresponding[child].push(originals[i]);
            } else {
                // Projection checks that every possible owner agrees on each type.
                corresponding[child].clone_from(&originals);
            }
        }
    }
    corresponding
}

pub(crate) fn has_lifted(ex: &Expanded) -> bool {
    ex.state_instances.last().is_some_and(|&i| i != 0)
        || ex.action_instances.last().is_some_and(|&i| i != 0)
        || !ex.requests.is_empty()
        || ex.root.resources.iter().any(|r| r.name.contains('#'))
}

/// The parts of a state or action declaration that identify its checked type.
/// Owners stay in the expansion, in the same order.
#[derive(Default)]
pub(crate) struct Names {
    states: Vec<(String, Span)>,
    actions: Vec<(String, Span)>,
}

impl Names {
    pub(crate) fn take(full: &mut Expanded) -> Self {
        let root = std::mem::take(&mut full.root);
        full.root.span = root.span;
        full.root.resources = root.resources;
        full.root.mutations = root.mutations;
        // Projection follows declaration instances even when a state changes region.
        full.owners = Vec::new();
        full.region_instances.clear();
        full.thunks = Vec::new();
        full.curried_args.clear();
        full.sibling_captures.clear();
        Self {
            states: root.states.into_iter().map(|b| (b.name, b.span)).collect(),
            actions: root.actions.into_iter().map(|a| (a.name, a.span)).collect(),
        }
    }
}

pub(crate) fn project_types(
    full: &Expanded,
    types: &Types,
    selected: &Expanded,
) -> Result<Option<Types>, ()> {
    match project(full, Cow::Borrowed(types), selected, None)? {
        Cow::Borrowed(_) => Ok(None),
        Cow::Owned(types) => Ok(Some(types)),
    }
}

/// A lifted declaration's numeric suffix belongs to one expansion. Its
/// checked type belongs to the declaring instance and the written name.
pub(crate) fn project<'a>(
    full: &Expanded,
    mut types: Cow<'a, Types>,
    selected: &Expanded,
    pruned: Option<&Names>,
) -> Result<Cow<'a, Types>, ()> {
    let lifted = has_lifted(full) || has_lifted(selected);
    let surfaces = types.components[0].has_surfaces();
    if !lifted && !surfaces {
        return Ok(types);
    }
    let instances = checked_instances(full, selected);
    if surfaces {
        types.to_mut().components[0].place_surfaces(&instances);
    }
    if !lifted {
        return Ok(types);
    }
    type Row<'a> = (&'a str, Span, u32);
    fn key((name, span, _): Row<'_>, owner: usize) -> (&str, Span, usize) {
        let name = name
            .rsplit_once('#')
            .and_then(|(base, suffix)| suffix.parse::<u32>().ok().map(|_| base))
            .unwrap_or(name);
        (name, span, owner)
    }
    fn indices<'a, T: PartialEq>(
        types: &[T],
        ex: &Expanded,
        full: impl Iterator<Item = Row<'a>>,
        selected: impl Iterator<Item = Row<'a>>,
        instances: &[Vec<usize>],
    ) -> Option<Vec<usize>> {
        let mut by_id = BTreeMap::new();
        for (i, row) in full.enumerate() {
            let entry = by_id.entry(key(row, row.2 as usize)).or_insert(Some(i));
            // Route-list resources belong to the root and can repeat one source
            // declaration. A shared key is usable only if every type agrees.
            if entry.is_some_and(|j| types[i] != types[j]) {
                *entry = None;
            }
        }
        selected
            .map(|row| {
                let owners = instances[row.2 as usize].iter();
                let declarer = |at: usize| ex.declarer(at as u32) as usize;
                let mut found =
                    owners.map(|&at| by_id.get(&key(row, declarer(at))).copied().flatten());
                let first = found.next()??;
                found
                    .all(|i| i.is_some_and(|i| types[i] == types[first]))
                    .then_some(first)
            })
            .collect()
    }
    fn states<'a>(ex: &'a Expanded, taken: Option<&'a Names>) -> impl Iterator<Item = Row<'a>> {
        let names = taken.into_iter().flat_map(|n| &n.states);
        ex.root
            .states
            .iter()
            .map(|d| (d.name.as_str(), d.span))
            .chain(names.map(|(name, span)| (name.as_str(), *span)))
            .zip(&ex.state_instances)
            .map(|((name, span), &i)| (name, span, i))
    }
    fn actions<'a>(ex: &'a Expanded, taken: Option<&'a Names>) -> impl Iterator<Item = Row<'a>> {
        let names = taken.into_iter().flat_map(|n| &n.actions);
        ex.root
            .actions
            .iter()
            .map(|d| (d.name.as_str(), d.span))
            .chain(names.map(|(name, span)| (name.as_str(), *span)))
            .zip(&ex.action_instances)
            .map(|((name, span), &i)| (name, span, i))
    }
    fn resources(ex: &Expanded) -> impl Iterator<Item = Row<'_>> {
        ex.root.resources.iter().map(|r| {
            (
                r.name.as_str(),
                r.span,
                ex.requests.get(&r.name).map_or(0, |p| p.1),
            )
        })
    }
    fn mutations(ex: &Expanded) -> impl Iterator<Item = Row<'_>> {
        ex.root.mutations.iter().map(|m| {
            (
                m.name.as_str(),
                m.span,
                ex.requests.get(&m.name).map_or(0, |p| p.1),
            )
        })
    }
    let root = &types.components[0];
    let slots = indices(
        &root.slots,
        full,
        states(full, pruned),
        states(selected, None),
        &instances,
    )
    .ok_or(())?;
    let action_ids = indices(
        &root.actions,
        full,
        actions(full, pruned),
        actions(selected, None),
        &instances,
    )
    .ok_or(())?;
    let request_ids = indices(
        &root.resources,
        full,
        resources(full),
        resources(selected),
        &instances,
    )
    .ok_or(())?;
    let mutation_ids = indices(
        &root.mutations,
        full,
        mutations(full),
        mutations(selected),
        &instances,
    )
    .ok_or(())?;
    if action_ids
        .iter()
        .zip(&selected.root.actions)
        .any(|(&i, a)| root.actions[i].len() != a.params.len())
    {
        return Err(());
    }
    let pick = |items: &[Ty], ids: &[usize]| ids.iter().map(|&i| items[i].clone()).collect();
    let kept_order = |ids: &[usize], n: usize| ids.iter().copied().eq(0..n);
    if kept_order(&slots, root.slots.len())
        && kept_order(&action_ids, root.actions.len())
        && kept_order(&request_ids, root.resources.len())
        && kept_order(&mutation_ids, root.mutations.len())
    {
        return Ok(types);
    }
    let target = &mut types.to_mut().components[0];
    target.slots = pick(&target.slots, &slots);
    target.actions = action_ids
        .into_iter()
        .map(|i| target.actions[i].clone())
        .collect();
    target.resources = pick(&target.resources, &request_ids);
    target.mutations = pick(&target.mutations, &mutation_ids);
    Ok(types)
}

pub(crate) use crate::components_signatures::{
    action_prop_params, bare_signatures, with_signatures, AllSignatures, Signatures,
};

pub(crate) use crate::components_frames_exprs::{
    bundled_family, is_non_literal_symbol_expr, scoped_style_results, style_prop_reads,
    style_results,
};
