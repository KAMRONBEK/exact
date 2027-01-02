//! Where the calls of an expanded view stand, and what around each keeps it inline.
use super::*;

/// Keep uses inline when lowering depends on an ancestor or a label needs the title text.
/// Note: `button` and `list` are checked per-element below (bare `button` with
/// `appearance="none"` and non-cell `list` with `listStyle="none"` do not taint
/// pure-display bodies; `LLP 1243.002` D4). A `canvas` or a bare `button` changes only the
/// look of a button ([`Lowerer::drawn_apart`](crate::Lowerer::drawn_apart)).
/// A `text` or a `p` has a context of its own ([`ContextKey::in_text`]).
const BAD_TAGS: &[&str] = &["dl", "g", "label", "option", "select", "svg", "time"];
/// A use can share a body under these parents. Section containers, `ul`, `ol`, `li` and
/// table cells lower to a `view` whose semantic tag leaves child lowering unchanged. A
/// `list` that [`reads_rows`] is excepted, and a `scroll` counts if it is a [`plain_scroller`].
const PLAIN: &[&str] = &[
    "view", "column", "row", "button", "link", "main", "header", "section", "nav", "article",
    "aside", "dialog", "footer", "fieldset", "legend", "list", "ul", "ol", "li", "td", "th",
];
/// Attributes that a cost report names on the element that keeps a call inline.
const ROW_ATTRS: &[&str] = &[
    "virtualized",
    "reorderdrop",
    "-exact-max-zoom",
    "-exact-scroll-clip-margin",
    "swipeLeading",
    "swipeTrailing",
];
const WINDOW_ATTRS: &[&str] = &["virtualized"];
const SCROLLER_ATTRS: &[&str] = &["navigationScroll", "viewport-fit"];
const INHERITED_ATTRS: &[&str] = &["-exact-control-size", crate::system_spacing::DEFAULT_GAP];

/// Keep `n` as the nearest element that is `on`.
fn set<'a>(at: &mut Option<&'a Node>, n: &'a Node, on: bool) {
    if on {
        *at = Some(n);
    }
}

/// What the nodes around a call say about it. Each `Option` holds the nearest node that says so.
#[derive(Clone, Copy, Default)]
struct Place<'a> {
    /// The nearest element, or the call whose windowed list holds the node.
    near: Option<&'a Node>,
    /// `near` is a [`PLAIN`] container.
    plain: bool,
    /// `near` is a popover.
    popover: bool,
    /// `near` is a paragraph that can hold a shared call among its runs.
    in_text: bool,
    /// Inside `a11y-merge`.
    merged: Option<&'a Node>,
    /// Inside a node that every shared body would have to know.
    bad: Option<Cause<'a>>,
    /// Inside a virtualized list with the platform's rows.
    cell: Option<&'a Node>,
    windowed: Option<&'a Node>,
    /// Where a button is a box.
    boxed: Option<&'a Node>,
    dialog: Option<&'a Node>,
    header: Option<&'a Node>,
    pinned: Option<&'a Node>,
    /// Where an element around it changes how a scroller lowers.
    scroller: Option<&'a Node>,
    route: Option<&'a Node>,
    /// Inside a `for` or a shared body.
    repeated: bool,
}

/// Each retained use site's context in an expanded view: `Some(ContextKey)` when its
/// nearest element is a [`PLAIN`] container or a paragraph with no tainting ancestor and the
/// caller supplies suitable SVG tints and action bindings.
#[allow(clippy::too_many_arguments)]
pub(super) fn use_contexts<'a>(
    file: &contract_syntax::File,
    (caller, types): (&'a Component, &contract_types::ComponentTypes),
    instances: &[contract_syntax::Instance],
    use_parents: &[u32],
    chains: &mut contract_syntax::inline::CallChainInterner,
    task_frames: &BTreeMap<String, Span>,
    styles: &BTreeMap<&str, &[Attr]>,
    svg_tint_props: &BTreeMap<String, BTreeSet<String>>,
    dimension_props: &crate::components_svg_tint::StyleProps,
    caller_mode: Option<&dyn Fn(&str) -> bool>,
    optional_paint_props: &BTreeMap<
        String,
        BTreeMap<String, BTreeSet<exact_kernel_style::StyleId>>,
    >,
    empty_guard_props: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
    untyped_actions: &BTreeMap<&str, Signatures<'_>>,
    boxed: &dyn Fn(&str) -> bool,
    around: &Around<'_>,
    repeated: Option<&RepeatedIds<'_>>,
    strict: bool,
    root_plain: bool,
    scrollers: &BTreeSet<&str>,
) -> UseContexts<'a> {
    let mut out = UseContexts::new();
    // A press may supply a MouseEvent even with no explicit arguments.
    // Check each binding after expansion resolves injects and captures.
    let actions = std::cell::OnceCell::new();
    let fully_bound = |name: &str, args: &[Attr]| {
        let Some(props) = untyped_actions.get(name) else {
            return true;
        };
        let index = actions.get_or_init(|| {
            crate::root_names::first(caller.actions.iter().map(|a| a.name.as_str()))
        });
        let takes = |target: &str| {
            if let Some(&i) = index.get(target) {
                return Some(caller.actions[i].params.len());
            }
            // A shared body can pass on an action that it was given.
            let mut inputs = component_inputs(caller).zip(&types.props);
            let (_, ty) = inputs.find(|(p, _)| p.name == target)?;
            let found = untyped_actions.get(caller.name.as_str());
            let found = found.and_then(|found| found.get(target)).map(Vec::as_slice);
            Some(found.or(action_prop_params(ty))?.len())
        };
        props.iter().all(|(prop, params)| {
            args.iter()
                .find(|a| a.name == *prop)
                .and_then(|a| crate::components_frames::split_action_arg(&a.value))
                .is_some_and(|(target, bound)| takes(target) == Some(bound.len() + params.len()))
        })
    };
    let start = Place {
        plain: root_plain,
        // The body of a component can be mounted by several calls.
        repeated: root_plain,
        ..Place::default()
    };
    let mut stack: Vec<(&Node, Place<'a>, Vec<&str>)> = caller
        .view
        .iter()
        .rev()
        .map(|n| (n, start, Vec::new()))
        .collect();
    let mut use_idx = 0usize;
    while let Some((n, mut at, shadowed)) = stack.pop() {
        match n {
            Node::Use {
                name,
                args,
                children,
                span,
            } => {
                let children = Node::fill_of(children, *span);
                let chain = use_parents.get(use_idx).map_or(
                    contract_syntax::inline::CallChainInterner::ROOT,
                    |&parent| chains.intern_instance(instances, parent),
                );
                use_idx += 1;
                let tint_ok =
                    crate::components_svg_tint::use_tint_proved(file, name, args, svg_tint_props);
                let dim_ok = crate::components_svg_tint::use_dimension_proved(
                    file,
                    name,
                    args,
                    dimension_props,
                    caller,
                    &shadowed,
                    fns,
                );
                let opt_paint_ok = crate::components_svg_tint::use_optional_paint_proved(
                    file,
                    name,
                    args,
                    optional_paint_props,
                    caller,
                    &shadowed,
                    fns,
                );
                let guard_ok = empty_guard_props.get(name).is_none_or(|props| {
                    // Every call that keeps this caller's own body passes these empty.
                    let own = empty_guard_props.get(&caller.name);
                    components_empty::passes(file, name, args, props, |from| {
                        contract_syntax::inline::visible_prop(caller, from, &shadowed).is_some()
                            && own.is_some_and(|own| own.contains(from))
                    })
                });
                let pictures = around.pictures.contains(name.as_str());
                let refuses = |node: Option<&'a Node>, attrs, refuses: bool| {
                    refuses.then_some(Cause { node: node?, attrs })
                };
                let reads_place = refuses(
                    at.dialog,
                    &[],
                    at.dialog.is_some() && around.reads_dialog(file, name, args, children),
                )
                .or_else(|| refuses(at.header, &[], around.readouts.contains(name.as_str())))
                .or_else(|| {
                    refuses(
                        at.scroller,
                        SCROLLER_ATTRS,
                        scrollers.contains(name.as_str()),
                    )
                })
                .or_else(|| refuses(at.route, &["navigationKey"], around.route_choices.has(name)))
                .or_else(|| {
                    refuses(
                        at.windowed,
                        WINDOW_ATTRS,
                        pictures || around.scrolled.has_window(name),
                    )
                })
                .or_else(|| refuses(at.near, &[], at.in_text && pictures))
                .or_else(|| refuses(at.boxed, &[], at.boxed.is_some() && boxed(name)))
                .or_else(|| refuses(at.cell, WINDOW_ATTRS, !task_frames.contains_key(name)));
                let sized_scroll = strict
                    && around.scrolled.in_sized_box(name)
                    && around.children_may_scroll(children);
                let (context, bad_kind) = if !fully_bound(name, args) {
                    (None, Some("unproved_action"))
                } else if !tint_ok || !dim_ok || !opt_paint_ok {
                    (None, Some("unproved_tint"))
                } else if at.pinned.is_some() && caller_mode.is_some_and(|reads| reads(name)) {
                    (None, Some("caller_mode"))
                } else if repeated
                    .is_some_and(|ids| ids.in_call(file, name, args, caller, &shadowed))
                {
                    (None, Some("repeated-id"))
                } else if !guard_ok {
                    (None, Some("open-guard"))
                } else if holds_page(children) {
                    (None, Some("page_scroll"))
                } else if around.scrolled.reads_children(name, children, at.repeated) {
                    (None, Some("scroller_reads_children"))
                } else if sized_scroll {
                    (None, Some("sized_children_scroll"))
                } else if (at.plain || at.in_text) && at.bad.is_none() && reads_place.is_none() {
                    (
                        Some(ContextKey {
                            popover_child: at.popover,
                            a11y_merged: at.merged.is_some(),
                            style: 0,
                            in_text: at.in_text,
                            sectioned: around.scrolled.sectioned(name, children),
                        }),
                        None,
                    )
                } else {
                    (None, Some("tainted"))
                };
                let cause = match (context, bad_kind) {
                    (Some(key), _) if key.a11y_merged => refuses(at.merged, &["a11y-merge"], true),
                    (Some(key), _) => {
                        refuses(at.near, &["popover"], key.popover_child || key.in_text)
                    }
                    (_, Some("caller_mode")) => refuses(at.pinned, &["-exact-mode"], true),
                    (_, Some("tainted")) => at
                        .bad
                        .or_else(|| refuses(at.near, ROW_ATTRS, !at.plain && !at.in_text))
                        .or(reads_place),
                    _ => None,
                };
                out.entry(name.as_str()).or_default().push(UseEntry {
                    span: *span,
                    chain,
                    context,
                    why: bad_kind,
                    around: cause,
                });
                let window = around.scrolled.in_window(name);
                let sections = around.scrolled.in_sections(name);
                if around.scrolled.in_list(name) || sections && !window {
                    at.bad = Some(Cause {
                        node: n,
                        attrs: &[],
                    });
                }
                // A timed component keeps its frame, as in a windowed list without the call.
                set(&mut at.cell, n, sections && window);
                if window {
                    (at.plain, at.near, at.windowed) = (false, Some(n), Some(n));
                }
            }
            Node::WithStyle { .. } if strict => {
                at.bad = Some(Cause {
                    node: n,
                    attrs: &[],
                })
            }
            Node::Element { children, .. } if children.is_empty() => continue,
            Node::Element { tag, attrs, .. } => {
                let bad_button =
                    tag == "button" && !attr_is_literal(attrs, styles, "appearance", "none");
                let styled_list =
                    tag == "list" && !attr_is_literal(attrs, styles, "listStyle", "none");
                let windowed = crate::collection::is_virtual_list(tag, attrs);
                let virtual_cell = styled_list && windowed;
                let merges = attrs.iter().filter(|a| a.name == "a11y-merge");
                let bad_a11y_merge = merges.clone().any(|a| !matches!(a.value, Expr::Bool(..)));
                let dialog = tag == "dialog";
                at.plain = !bad_button
                    && !reads_rows(tag, attrs)
                    && (PLAIN.contains(&tag.as_str()) || tag == "scroll" && plain_scroller(attrs));
                at.popover = contract_syntax::inline::is_popover(attrs);
                at.near = Some(n);
                let merged = |a: &Attr| matches!(a.value, Expr::Bool(true, _));
                set(&mut at.merged, n, merges.clone().any(merged));
                at.in_text = around.runs && crate::tags::paragraph(tag);
                let role = |a: &Attr| {
                    a.name == "role"
                        && match &a.value {
                            Expr::Str(role, _) => role == "alertdialog",
                            _ => dialog,
                        }
                };
                let taint: Option<&'static [&'static str]> = if bad_button {
                    Some(&["appearance"])
                } else if styled_list && !virtual_cell {
                    Some(&["listStyle"])
                } else if bad_a11y_merge {
                    Some(&["a11y-merge"])
                } else if attrs.iter().any(role) {
                    Some(&["role"])
                } else if BAD_TAGS.contains(&tag.as_str()) {
                    Some(&[])
                } else if strict
                    && crate::components_frames::sets_inherited_style(tag, attrs, styles)
                {
                    Some(INHERITED_ATTRS)
                } else {
                    None
                };
                if let Some(attrs) = taint {
                    at.bad = Some(Cause { node: n, attrs });
                }
                set(&mut at.cell, n, virtual_cell);
                set(&mut at.windowed, n, windowed);
                set(&mut at.boxed, n, crate::buttons::boxes_buttons(n));
                set(&mut at.header, n, tag == "header");
                set(&mut at.dialog, n, dialog);
                if caller_mode.is_some() && at.pinned.is_none() {
                    let pin = |a: &Attr| a.name == "-exact-mode";
                    let pinned = attrs.iter().any(pin)
                        || attrs.iter().any(|a| a.name == "class")
                            && crate::class::classed(attrs, &file.styles).iter().any(pin);
                    set(&mut at.pinned, n, pinned);
                }
                set(&mut at.route, n, around.route_choices.read_by(n));
                let places = !around.scrollers.is_empty() && places_scroller(n, styles);
                set(&mut at.scroller, n, places);
            }
            Node::Each { .. } => at.repeated = true,
            _ => {}
        }
        // This also visits the calls in the children of a call.
        for (kids, binds) in n.scoped_child_lists().into_iter().rev() {
            let next_shadowed = if binds.is_empty() {
                shadowed.clone()
            } else {
                let mut s = shadowed.clone();
                s.extend(binds.iter());
                s
            };
            stack.extend(kids.iter().rev().map(|c| (c, at, next_shadowed.clone())));
        }
    }
    out
}
