//! What the elements around each call say about it, read from an expanded view.
use super::*;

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
    let mut stack: Vec<(&Node, Place, Vec<&str>)> = caller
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
                let reads_place = at.dialog && around.reads_dialog(file, name, args, children)
                    || at.header && around.readouts.contains(name.as_str())
                    || at.scroller && scrollers.contains(name.as_str())
                    || at.route && around.route_choices.has(name)
                    || at.windowed && around.scrolled.has_window(name)
                    || (at.in_text || at.windowed) && around.pictures.contains(name.as_str());
                let sized_scroll = strict
                    && around.scrolled.in_sized_box(name)
                    && around.children_may_scroll(children);
                let (context, bad_kind) = if !fully_bound(name, args) {
                    (None, Some("unproved_action"))
                } else if !tint_ok || !dim_ok || !opt_paint_ok {
                    (None, Some("unproved_tint"))
                } else if at.pinned && caller_mode.is_some_and(|reads| reads(name)) {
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
                } else if (at.plain || at.in_text)
                    && !at.bad
                    && !reads_place
                    && !(at.boxed && boxed(name))
                    && (!at.cell || task_frames.contains_key(name))
                {
                    (
                        Some(ContextKey {
                            popover_child: at.popover,
                            a11y_merged: at.merged,
                            style: 0,
                            in_text: at.in_text,
                            sectioned: around.scrolled.sectioned(name, children),
                        }),
                        None,
                    )
                } else {
                    (None, Some("tainted"))
                };
                out.entry(name.as_str())
                    .or_default()
                    .push((*span, chain, context, bad_kind));
                let window = around.scrolled.in_window(name);
                let sections = around.scrolled.in_sections(name);
                at.bad |= around.scrolled.in_list(name) || sections && !window;
                // A timed component keeps its frame, as in a windowed list without the call.
                at.cell |= sections && window;
                if window {
                    (at.plain, at.windowed) = (false, true);
                }
            }
            Node::WithStyle { .. } => at.bad |= strict,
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
                at.merged |= merges
                    .clone()
                    .any(|a| matches!(a.value, Expr::Bool(true, _)));
                at.in_text = around.runs && crate::tags::paragraph(tag);
                at.bad |= strict
                    && crate::components_frames::sets_inherited_style(tag, attrs, styles)
                    || BAD_TAGS.contains(&tag.as_str())
                    || bad_button
                    || (styled_list && !virtual_cell)
                    || bad_a11y_merge
                    || attrs.iter().any(|a| {
                        a.name == "role"
                            && match &a.value {
                                Expr::Str(role, _) => role == "alertdialog",
                                _ => dialog,
                            }
                    });
                at.cell |= virtual_cell;
                at.windowed |= windowed;
                at.boxed |= crate::buttons::boxes_buttons(n);
                at.header |= tag == "header";
                at.dialog |= dialog;
                if caller_mode.is_some() && !at.pinned {
                    let pin = |a: &Attr| a.name == "-exact-mode";
                    at.pinned = attrs.iter().any(pin)
                        || attrs.iter().any(|a| a.name == "class")
                            && crate::class::classed(attrs, &file.styles).iter().any(pin);
                }
                at.route |= around.route_choices.read_by(n);
                at.scroller |= !around.scrollers.is_empty() && places_scroller(n, styles);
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
