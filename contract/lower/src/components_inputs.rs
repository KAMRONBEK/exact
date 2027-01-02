//! Which inputs a shared body can read without expanding its calls.

use crate::components::{component_inputs, component_reads};
#[cfg(test)]
use crate::components_admit::AdmissionWork;
use crate::components_frames::{bundled_family, style_prop_reads, style_results};
use contract_syntax::{Attr, Component, Expr, Node, Nodes, Part, Span, VisitSpans};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;

pub(crate) enum StyleCheckKind {
    Value,
    ScrollLimit { seen: bool },
    SchemeColour,
}

/// The sizes that calls give an element share the place of its `style`.
type StyleRows<'a> = BTreeMap<
    (contract_syntax::Span, &'a str),
    (
        &'a str,
        &'static [exact_kernel_style::StyleId],
        StyleCheckKind,
    ),
>;

/// The design's family tokens, folded only when a shared component's font needs them.
type FamilyTokens<'f> = dyn Fn() -> &'f BTreeMap<String, Vec<String>> + 'f;

#[derive(Default)]
pub(crate) struct SharedInputs<'a> {
    pub(crate) styles: StyleRows<'a>,
    pub(crate) images: BTreeMap<Span, (&'a str, bool)>,
    pub(crate) tint_props: BTreeSet<&'a str>,
    /// String props read by dimension/color style expressions (such as `max-height=maxHeight`,
    /// `unstretchedWidth(w, h, maxHeight)`, or `background-color=fill`): admitted only when
    /// every call site passes a proved static non-`var(` string literal, pure fn, unshadowed
    /// caller derive, or forwarded proved prop.
    pub(crate) dimension_props: BTreeMap<&'a str, crate::components_svg_tint::StyleUse>,
    /// Whether a string needs expansion because the web cannot enumerate it for this style.
    pub(crate) web_literal: Option<&'a Attr>,
    pub(crate) caller_mode: bool,
    /// Optional SVG paint props (`option<string>`) mapped to the exact `StyleId`s that
    /// consume them (`Fill`, `Stroke`), validated strictly per consumer style.
    pub(crate) optional_paint_props: BTreeMap<&'a str, BTreeSet<exact_kernel_style::StyleId>>,
    pub(crate) computed_template: bool,
    pub(crate) hidden_prop: bool,
    /// A size reads its number through another prop, such as a field of a record.
    pub(crate) number_within: Option<&'a Attr>,
}

/// The deepest chain of unsettled derive reads a use of `c` starts, a prop read one more.
pub(crate) fn derive_depth(c: &Component) -> usize {
    if c.derives.is_empty() {
        return 1;
    }
    let index: BTreeMap<_, _> = (c.derives.iter().enumerate())
        .map(|(i, d)| (d.name.as_str(), i))
        .collect();
    let props: BTreeSet<_> = component_inputs(c).map(|p| p.name.as_str()).collect();
    let mut depth = vec![0usize; c.derives.len()];
    for i in component_reads(c, true).1 {
        let (mut most, mut operands) = (0, vec![&c.derives[i].expr]);
        while let Some(e) = operands.pop() {
            if let Expr::Ident(n, _) | Expr::Call(n, _, _) = e {
                match index.get(n.as_str()) {
                    Some(&d) if d != i => most = most.max(depth[d]),
                    _ if props.contains(n.as_str()) => most = most.max(1),
                    _ => {}
                }
            }
            operands.extend(e.operands());
        }
        depth[i] = most + 1;
    }
    depth.into_iter().max().unwrap_or(0).max(1)
}

/// Whether AppKit decides from the caller's action to show the menu of a text in `c`.
pub(crate) fn text_menu_needs_caller(
    c: &Component,
    types: &contract_types::ComponentTypes,
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    let action = |ty| matches!(ty, &contract_types::Ty::Action(_));
    types.props.iter().any(action)
        && Node::walk(&c.view).any(|n| {
            let Node::Element { tag, attrs, .. } = n else {
                return false;
            };
            if tag != "text" || !attrs.iter().any(|a| a.name == "contextmenu") {
                return false;
            }
            let style = |name: &str| styles.get(name).copied();
            let Ok(class) = crate::class::rows(attrs, &style, &[]) else {
                return true;
            };
            let rows = class.as_ref().map_or(&[][..], |(_, rows)| rows.as_slice());
            attrs.iter().chain(rows).any(|row| {
                row.name == "user-select" && !matches!(&row.value, Expr::Str(s, _) if s == "none")
            })
        })
}

/// The component whose text menu costs the call at `call` its frame, with the component called.
pub(crate) fn text_menu_at<'a>(
    file: &'a contract_syntax::File,
    types: &contract_types::Types,
    call: Span,
) -> Option<(&'a Component, &'a Component)> {
    let named = |name: &str| file.components.iter().position(|c| c.name == name);
    let mut calls = file.components.iter().flat_map(|c| Node::walk(&c.view));
    let target = calls.find_map(|n| match n {
        Node::Use { name, span, .. } if *span == call => named(name),
        _ => None,
    })?;
    let styles = file.styles.iter();
    let styles = styles.map(|s| (s.name.as_str(), s.attrs.as_slice()));
    let styles: BTreeMap<_, _> = styles.collect();
    let (mut seen, mut pending) = (BTreeSet::new(), vec![target]);
    while let Some(i) = pending.pop() {
        let c = &file.components[i];
        if !seen.insert(i) {
            continue;
        }
        if text_menu_needs_caller(c, types.components.get(i)?, &styles) {
            return Some((c, &file.components[target]));
        }
        let children = crate::components_frames::direct_use_targets(c);
        pending.extend(children.into_iter().filter_map(named));
    }
    None
}

/// For a nested call the page can supply one state to every instance. A local
/// with the same spelling belongs to the body, so give the page read its own name.
pub(crate) const PAGE_STATE: &str = "@provided:";

/// A shared body has no provider stack. Keep it only when it can pass each
/// child the binding that expansion would find at every call.
pub(crate) fn nested_inputs(
    file: &contract_syntax::File,
    types: &contract_types::Types,
    expanded: &contract_syntax::Component,
    keep: &mut BTreeSet<String>,
    mut detail: Option<&mut crate::components_costs::Detail>,
) -> BTreeMap<Span, Vec<Attr>> {
    let components = file.components.iter().zip(&types.components).skip(1);
    let children: BTreeMap<_, _> = components
        .clone()
        .filter(|(c, _)| !c.injects.is_empty() && keep.contains(&c.name))
        .map(|(c, ct)| (c.name.as_str(), (c, &ct.props[c.props.len()..])))
        .collect();
    let mut bindings = BTreeMap::new();
    if children.is_empty() {
        return bindings;
    }

    let root = &file.components[0];
    let local: BTreeSet<_> = file
        .components
        .iter()
        .skip(1)
        .flat_map(Component::provider_bindings)
        .chain(&root.exposes)
        .map(|b| b.name.as_str())
        .collect();
    let page: BTreeMap<_, _> = root
        .provides
        .iter()
        .map(|b| (b.name.as_str(), &b.expr))
        .collect();
    // A routed page's types also cover the states that expansion puts before its own.
    let states: BTreeMap<_, _> = expanded
        .states
        .iter()
        .zip(&types.components[0].slots)
        .map(|(s, ty)| (s.name.as_str(), ty))
        .collect();

    for (parent, pt) in components {
        if !keep.contains(&parent.name) {
            continue;
        }
        // A default belongs only to its declaration. A required inject, on
        // the other hand, must have found a provider above this body.
        let required = parent
            .injects
            .iter()
            .zip(pt.props.iter().skip(parent.props.len()))
            .filter(|(p, _)| file.prop_default(&parent.name, &p.name).is_none());
        let shadowed = std::cell::LazyCell::new(|| {
            Node::walk(&parent.view)
                .flat_map(Node::scoped_child_lists)
                .flat_map(|(_, names)| names.iter())
                .collect::<BTreeSet<_>>()
        });
        for node in Node::walk(&parent.view) {
            let Node::Use { name, span, .. } = node else {
                continue;
            };
            let Some(&(child, inputs)) = children.get(name.as_str()) else {
                continue;
            };
            let mut args = Vec::new();
            for (p, ty) in child.injects.iter().zip(inputs) {
                let key = p.name.as_str();
                let value = if required.clone().any(|(q, t)| q.name == key && t == ty)
                    && !shadowed.contains(key)
                {
                    Expr::Ident(p.name.clone(), *span)
                } else if local.contains(key) {
                    break;
                } else if let Some(binding) = page.get(key) {
                    let Expr::Ident(state, at) = binding else {
                        break;
                    };
                    if states.get(state.as_str()) != Some(&ty) {
                        break;
                    }
                    Expr::Ident(format!("{PAGE_STATE}{state}"), *at)
                } else if let (Some(value), Some(ty)) = (file.filled_default(name, key), &p.ty) {
                    let at = value.span();
                    Expr::Typed(Box::new(value), ty.clone(), at)
                } else {
                    break;
                };
                args.push(Attr {
                    name: p.name.clone(),
                    value,
                    span: *span,
                    written: false,
                });
            }
            if args.len() != child.injects.len() {
                if let Some(trace) = detail.as_deref_mut() {
                    let input = &child.injects[args.len()];
                    let mut at = trace.at("child", &child.name, *span);
                    at["input"] = trace.at("inject", &input.name, input.span);
                    let why = if local.contains(input.name.as_str()) {
                        "local-provider"
                    } else if page.contains_key(input.name.as_str()) {
                        "provider-not-state"
                    } else {
                        "missing-shared-input"
                    };
                    at["reason"] = why.into();
                    let locals = file.components.iter().skip(1).flat_map(|c| {
                        c.provides
                            .iter()
                            .map(|b| ("provide", b))
                            .chain(c.exposes.iter().map(|b| ("expose", b)))
                    });
                    let providers = locals
                        .chain(root.exposes.iter().map(|b| ("expose", b)))
                        .chain(root.provides.iter().map(|b| ("provide", b)));
                    if let Some((kind, binding)) =
                        providers.into_iter().find(|(_, b)| b.name == input.name)
                    {
                        at["provider"] = trace.at(kind, &binding.name, binding.span);
                    }
                    trace.block(&parent.name, at);
                }
                keep.remove(&parent.name);
                break;
            }
            bindings.insert(*span, args);
        }
    }
    bindings
}

/// Expansion leaves the injects of a call in a shared body unbound. Add the
/// bindings proved for the entire page.
pub(crate) fn bind_nested_inputs(
    called: &mut [Component],
    keep: &BTreeSet<String>,
    bindings: &BTreeMap<Span, Vec<Attr>>,
) {
    if bindings.is_empty() {
        return;
    }
    for c in called.iter_mut().skip(1).filter(|c| keep.contains(&c.name)) {
        Nodes::change_once(&mut c.view, &mut |node| {
            if let Node::Use { args, span, .. } = node {
                if let Some(inputs) = bindings.get(span) {
                    args.extend_from_slice(inputs);
                }
            }
        });
    }
}

pub(crate) fn shared_inputs<'a>(
    c: &'a Component,
    (types, all): (&contract_types::ComponentTypes, &contract_types::Types),
    file: &'a contract_syntax::File,
    views: &BTreeMap<String, crate::DeclaredView>,
    family_tokens: &FamilyTokens<'_>,
    (strict, keyed): (bool, bool),
    styles: &BTreeMap<&str, &[Attr]>,
) -> Result<SharedInputs<'a>, Option<&'a Attr>> {
    use crate::{
        tags::{self, AttrTarget},
        values::{self, PropSyntax},
    };
    use contract_types::Ty;
    // Slot fills compile in the caller. Keep their enclosing direction in that scope.
    if c.slot
        && Node::walk(&c.view).any(|node| {
            crate::components::directed_children(node, &|name| styles.get(name).copied())
                .is_some_and(|body| Node::walk(body).any(|n| matches!(n, Node::Children { .. })))
        })
        && contract_analyze::declares_shortcuts(file)
    {
        return Err(None);
    }
    if text_menu_needs_caller(c, types, styles) {
        return Err(None);
    }
    let mut inputs = SharedInputs::default();
    let props: BTreeMap<_, _> = component_inputs(c)
        .zip(&types.props)
        .map(|(p, ty)| (p.name.as_str(), ty))
        .collect();
    let derives: BTreeMap<_, _> = c
        .derives
        .iter()
        .map(|d| (d.name.as_str(), &d.expr))
        .collect();
    let fns: BTreeMap<_, _> = file.fns.iter().map(|f| (f.name.as_str(), f)).collect();
    // A colour shows a state's start value, so it reads what that value reads.
    let mut sources = derives.clone();
    sources.extend(c.states.iter().map(|s| (s.name.as_str(), &s.expr)));
    // A name that the view binds can hide a prop, a state or a derive of another type.
    let view_names: BTreeSet<&str> = Node::walk(&c.view)
        .flat_map(Node::scoped_child_lists)
        .flat_map(|(_, binds)| binds.iter())
        .collect();
    let scope = std::cell::OnceCell::new();
    let resolved = std::cell::OnceCell::new();
    let infers = |value: &Expr, ty: Ty| {
        let scope = scope.get_or_init(|| {
            let mut scope = all.component_scope(c, types).for_probe();
            for name in &view_names {
                scope.push_let(name, 0, Ty::Unknown);
            }
            scope
        });
        contract_types::infer(value, scope, &all.shapes) == Ok(ty)
    };
    let numbers = std::cell::OnceCell::new();
    let scroller = |node: &Node| matches!(node, Node::Element { tag, .. } if crate::components_frames::is_scroller(tag));
    let limits = |name: &str| matches!(name, "height" | "max-height");
    let scrolls = std::cell::LazyCell::new(|| Node::walk(&c.view).any(scroller));

    let reads_prop = |value: &Expr| {
        value
            .walk()
            .any(|e| matches!(e, Expr::Ident(id, _) if props.contains_key(id.as_str())))
    };
    for node in Node::walk(&c.view) {
        // Substitute literal shortcut arguments before selecting a host spelling.
        if node.exprs().flat_map(Expr::walk).any(|e| {
            matches!(e, Expr::Call(f, args, _) if f == "formatShortcut" && args.iter().any(reads_prop))
        }) {
            return Err(None);
        }
        // The rows of `with style` land on elements, so they pass the same check.
        let (tag, positional, attrs): (&str, &[Expr], &[Attr]) = match node {
            Node::Element {
                tag,
                positional,
                attrs,
                ..
            } => (tag, positional, attrs),
            Node::WithStyle { attrs, .. } if strict => ("", &[], attrs),
            _ => continue,
        };
        let reads_input = |value: &Expr| value.walk().any(|e| matches!(e, Expr::Ident(..)));
        if positional.first().is_some_and(|value| {
            tags::tag(tag)
                .and_then(|tag| tag.positional)
                .is_some_and(|prop| match values::prop_syntax(tag, prop) {
                    PropSyntax::Value => false,
                    PropSyntax::Symbol if matches!(value, Expr::Ident(..)) => {
                        inputs.images.insert(node.span(), (&c.name, false));
                        false
                    }
                    PropSyntax::Symbol => !crate::components_frames::is_non_literal_symbol_expr(
                        value, &props, &derives,
                    ),
                    _ => true,
                })
                && reads_input(value)
        }) {
            return Err(None);
        }
        for a in attrs {
            if matches!(
                a.value,
                Expr::Str(..) | Expr::Number(..) | Expr::Bool(..) | Expr::None(..)
            ) {
                continue;
            }
            // The provider checks its own props. Only box rows need style checks.
            if crate::native_typed::declares_prop(views, tag, &a.name) {
                continue;
            }
            let name = if let Some((state, row)) = contract_syntax::state::state_of(&a.name) {
                if crate::states::literal_rows(state) && reads_input(&a.value) {
                    return Err(Some(a));
                }
                row
            } else {
                &a.name
            };
            // An authored test does not start when a shared body computes `outline-style`.
            let literal = name == "aria-keyshortcuts" && reads_prop(&a.value)
                || tags::requires_authored_value(name)
                || matches!(name, "a11y-merge" | "accept" | "outline-style")
                || matches!(
                    name,
                    "-exact-safe-area-extend"
                        | "-exact-safe-area-ignore"
                        | "-exact-safe-area-padding"
                        | "-exact-additional-safe-area"
                )
                || (name == "type" && !contract_syntax::text_input_type(&a.value));
            if literal && reads_input(&a.value) {
                return Err(Some(a));
            }
            let Some(target) = tags::attr(name) else {
                continue;
            };
            let operands = || style_results(&a.value).flat_map(Expr::walk);
            match target {
                AttrTarget::Prop(prop) | AttrTarget::InvertedBoolProp(prop) => {
                    let syntax = values::prop_syntax(name, prop);
                    if syntax == PropSyntax::Value
                        || !operands().any(|e| matches!(e, Expr::Ident(..)))
                    {
                        continue;
                    }
                    match syntax {
                        PropSyntax::AriaBool => {}
                        PropSyntax::AriaWords(_, words) if values::aria_takes_bool(words) => {}
                        _ => return Err(Some(a)),
                    }
                    // A constant derive can inline to a string that needs checking or rewriting.
                    let reads_bools = || {
                        style_prop_reads(&a.value, &derives, &BTreeMap::new(), &props).is_some_and(
                            |reads| {
                                !reads.is_empty()
                                    && reads.iter().all(|id| {
                                        !view_names.contains(id)
                                            && matches!(props.get(id), Some(Ty::Bool))
                                    })
                            },
                        )
                    };
                    if !infers(&a.value, Ty::Bool) && !reads_bools() {
                        return Err(Some(a));
                    }
                    // Label extraction skips a literal aria-hidden=true after substitution.
                    if name == "aria-hidden" && matches!(a.value, Expr::Ident(..)) {
                        inputs.hidden_prop = true;
                    }
                    continue;
                }
                AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand => {}
                _ => continue,
            }
            let syntax = values::style_syntax(&target);
            let drawing =
                |tag| tag == "svg" || crate::components_frames::SVG_INNER_TAGS.contains(&tag);
            if (syntax != values::StyleSyntax::Value || !props.is_empty())
                && operands().any(|e| matches!(e, Expr::Ident(..)))
            {
                // A view binding can hide the derive that supplies a bounded number.
                if operands().any(|e| {
                    matches!(e, Expr::Ident(id, _) if view_names.contains(id.as_str())
                        && derives.contains_key(id.as_str()))
                }) {
                    return Err(Some(a));
                }
                let colour =
                    matches!(&target, AttrTarget::Styles(rows) if values::scheme_colours(rows));
                let read = style_prop_reads(
                    &a.value,
                    if colour { &sources } else { &derives },
                    &fns,
                    &props,
                );
                use values::StyleSyntax;
                let rows = match target {
                    AttrTarget::Styles(rows) => rows,
                    _ => &[],
                };
                // Only expansion shows lowering the words of a box, the name of an animation or
                // a design token. A call with a key cannot expand, and checks what it supplies.
                let framed = match syntax {
                    StyleSyntax::Value => true,
                    // A native host reads the words that the calls supply only as literals.
                    StyleSyntax::EnumKeywords => {
                        let own = |read: &BTreeSet<&str>| {
                            !read.iter().any(|name| props.contains_key(name))
                        };
                        read.as_ref().is_some_and(own)
                            && (values::run_time_words(rows) || keyed && values::box_words(rows))
                    }
                    StyleSyntax::Grid => keyed,
                    StyleSyntax::Motion => keyed && !transforms(attrs, file),
                    StyleSyntax::Sides => {
                        let resolved = resolved.get_or_init(|| {
                            let all = contract_syntax::inline::resolved_derives(c);
                            let all = all.unwrap_or_default().into_iter();
                            all.map(|(d, value)| (d.name.clone(), value)).collect()
                        });
                        let number = |e: &Expr| infers(e, Ty::Number);
                        !values::box_words(rows)
                            && (one_side(&a.value, file, resolved, &view_names, &number)
                                || (colour
                                    && read.as_ref().is_some_and(|read| {
                                        !read.is_empty()
                                            && read.iter().all(|name| {
                                                matches!(props.get(name), Some(Ty::String))
                                            })
                                    })))
                    }
                    StyleSyntax::Shorthand => {
                        matches!(target, AttrTarget::Flex)
                            && literal_flex(&a.value, &derives, &view_names)
                    }
                    StyleSyntax::FontFamily
                    | StyleSyntax::IntrinsicHeight
                    | StyleSyntax::ContentVisibility
                    | StyleSyntax::ModePins
                    | StyleSyntax::PortableKeywords => false,
                };
                if !framed {
                    return Err(Some(a));
                }
                // Lowering checks the literals of a `flex` in the shared body.
                if matches!(target, AttrTarget::Flex) {
                    continue;
                }
                let is_number = || infers(&a.value, Ty::Number);
                // An `Option<number>` prop (e.g. `ButtonCore.pressedRadius`) can carry a
                // negative payload at runtime. Inline lowering ignores negative layout lengths
                // (`width`, `height`) at boot while a framed body rejects them with
                // `MalformedStyle`; only explicit radius/stroke-width rows match identically.
                let opt_number_ok = matches!(&target, AttrTarget::Styles(rows) if !rows.is_empty() && rows.iter().all(|row| {
                    matches!(
                        row,
                        exact_kernel_style::StyleId::BorderRadiusTopLeft
                            | exact_kernel_style::StyleId::BorderRadiusTopRight
                            | exact_kernel_style::StyleId::BorderRadiusBottomLeft
                            | exact_kernel_style::StyleId::BorderRadiusBottomRight
                            | exact_kernel_style::StyleId::Rx
                            | exact_kernel_style::StyleId::Ry
                            | exact_kernel_style::StyleId::StrokeWidth
                    )
                }));
                // Result arms alone lose the enum that selects a function's answer.
                // For templates also trace the arguments, through any derives.
                let input = style_alias(&a.value, &derives);
                let computed = matches!(input, Expr::Template(..)) && {
                    let non_number =
                        |id: &str| props.get(id).is_some_and(|ty| !matches!(ty, Ty::Number));
                    input
                        .walk()
                        .any(|e| matches!(e, Expr::Ident(id, _) if non_number(id)))
                        || style_prop_reads(input, &derives, &BTreeMap::new(), &props)
                            .is_none_or(|reads| reads.into_iter().any(non_number))
                };
                if computed {
                    inputs.computed_template = true;
                    inputs.web_literal = Some(a);
                }
                let number_props = read.as_ref().is_some_and(|read| {
                    // A number that reads no input is constant, and can be one its row refuses.
                    (!read.is_empty() || !computed && !is_number())
                        && read.iter().filter_map(|name| props.get(name)).all(|ty| {
                            **ty == Ty::Number
                                || (opt_number_ok
                                    && matches!(ty, Ty::Option(inner) if **inner == Ty::Number))
                        })
                });
                if !number_props {
                    if is_number() {
                        let valid = matches!(&target, AttrTarget::Styles(rows)
                            if numbers
                                .get_or_init(|| BoundedNumbers::of(c, types, &props))
                                .are_valid(a, &a.value, name, rows, file, &all.shapes));
                        if !valid {
                            inputs.number_within = Some(a);
                        }
                    } else if !strict
                        && read.is_some()
                        && (!drawing(tag) || syntax == StyleSyntax::Motion)
                    {
                        // Each call checks the strings that it supplies.
                        continue;
                    } else if let (AttrTarget::Styles(rows), Some(read)) = (&target, read) {
                        let is_opt_paint = |name: &&str| {
                            drawing(tag)
                                && rows
                                    .iter()
                                    .all(|r| r.codec() == exact_kernel_style::StyleCodec::Paint)
                                && matches!(props.get(name), Some(Ty::Option(inner)) if **inner == Ty::String)
                        };
                        if let Some(prop) = crate::components_svg_tint::direct_svg_tint_prop(
                            tag, a, rows, &props, &derives,
                        ) {
                            inputs.tint_props.insert(prop);
                        } else if !drawing(tag)
                            && rows
                                .iter()
                                .all(|row| row.codec() == exact_kernel_style::StyleCodec::Dimension)
                            && !read.is_empty()
                            && read.iter().all(|name| {
                                matches!(props.get(name), Some(Ty::Number | Ty::String))
                            })
                        {
                            if !(limits(name) && scroller(node)) {
                                inputs.web_literal = Some(a);
                            }
                            for name in read {
                                if matches!(props.get(name), Some(Ty::String)) {
                                    inputs
                                        .dimension_props
                                        .insert(name, crate::components_svg_tint::StyleUse::Length);
                                }
                            }
                        } else if !drawing(tag)
                            && rows.iter().all(|row| {
                                row.codec() == exact_kernel_style::StyleCodec::Dimension
                                    || *row == exact_kernel_style::StyleId::LineHeight
                            })
                            && matches!(input, Expr::Template(..))
                            && numbers
                                .get_or_init(|| BoundedNumbers::of(c, types, &props))
                                .are_valid(a, input, name, rows, file, &all.shapes)
                        {
                            inputs.computed_template = true;
                            inputs.web_literal = Some(a);
                        } else if colour
                            && !read.is_empty()
                            && read.iter().all(|name| {
                                matches!(props.get(name), Some(Ty::String)) || is_opt_paint(name)
                            })
                            // Re-trace through `derives` only (excluding `c.states`) so any
                            // mutable state read stays unresolved and is rejected.
                            && style_prop_reads(&a.value, &derives, &fns, &props).is_some_and(
                                |direct| {
                                    !direct.is_empty()
                                        && direct.iter().all(|name| {
                                            matches!(props.get(name), Some(Ty::String))
                                                || is_opt_paint(name)
                                        })
                                },
                            )
                        {
                            for name in read {
                                if is_opt_paint(&name) {
                                    inputs.web_literal = Some(a);
                                    inputs
                                        .optional_paint_props
                                        .entry(name)
                                        .or_default()
                                        .extend(rows.iter().copied());
                                } else {
                                    use exact_kernel_style::StyleId::{
                                        BackgroundColor, Fill, Stroke,
                                    };
                                    inputs.caller_mode |=
                                        !matches!(rows, [Fill | Stroke | BackgroundColor]);
                                    inputs
                                        .dimension_props
                                        .entry(name)
                                        .or_insert(crate::components_svg_tint::StyleUse::Color);
                                }
                            }
                        } else {
                            return Err(Some(a));
                        }
                    } else {
                        return Err(Some(a));
                    }
                }
            }
            if let AttrTarget::Styles(rows) = target {
                // Inline lowering resolves the element's family, including a class's
                // family, before validating literal weights and styles.
                use exact_kernel_style::StyleId;
                if !file.fonts.is_empty()
                    && rows
                        .iter()
                        .any(|row| matches!(row, StyleId::FontWeight | StyleId::FontStyle))
                    && bundled_family(file, family_tokens(), attrs)
                {
                    return Err(Some(a));
                }
                let check = if limits(name) && *scrolls && !infers(&a.value, Ty::Number) {
                    StyleCheckKind::ScrollLimit { seen: false }
                } else {
                    StyleCheckKind::Value
                };
                inputs
                    .styles
                    .insert((a.span, a.name.as_str()), (&c.name, rows, check));
            }
            // Inline lowering checks each part of a shorthand chosen by a branch; a branch on
            // the system's scheme is refused there as it is for a longhand colour.
            if let (AttrTarget::Shorthand, Expr::Ternary(..)) = (target, &a.value) {
                let rows = crate::shorthands::rows(name);
                if values::scheme_colours(rows) {
                    inputs.styles.insert(
                        (a.span, a.name.as_str()),
                        (&c.name, rows, StyleCheckKind::SchemeColour),
                    );
                }
            }
        }
    }
    if inputs.hidden_prop && crate::a11y_merge::needs_pass(Node::walk(&c.view)) {
        return Err(None);
    }
    if !inputs.tint_props.is_empty()
        && !crate::components_svg_tint::is_self_contained_svg_component(c)
    {
        return Err(None);
    }
    Ok(inputs)
}

/// Follow aliases of the template itself. Component derives are acyclic.
fn style_alias<'a>(value: &'a Expr, derives: &BTreeMap<&str, &'a Expr>) -> &'a Expr {
    let mut input = crate::values::style_input(value);
    for _ in 0..derives.len() {
        let Expr::Ident(name, _) = input else { break };
        let Some(derive) = derives.get(name.as_str()) else {
            break;
        };
        input = crate::values::style_input(derive);
    }
    input
}

/// Whether a box shorthand has one value for every side, whichever way its choices go. A string
/// that the caller supplies can hold several, which only expansion splits. A number that is not
/// constant must be the whole length: the web prints no other template at run time.
fn one_side(
    value: &Expr,
    file: &contract_syntax::File,
    derives: &BTreeMap<String, Expr>,
    shadowed: &BTreeSet<&str>,
    number: &dyn Fn(&Expr) -> bool,
) -> bool {
    use exact_kernel_style::style::sides;
    let hidden = |value: &Expr| {
        let mut reads = value.walk();
        reads.any(|e| matches!(e, Expr::Ident(id, _) if shadowed.contains(id.as_str())))
    };
    if hidden(value) {
        return false;
    }
    let value = contract_syntax::inline::subst_values(value, derives);
    if hidden(&value) {
        return false;
    }
    let body = |name: &str| Some(&file.fns.iter().find(|f| f.name == name)?.body);
    let one = |text: &String| sides::values(text).len() == 1 && !sides::elliptical(text);
    // `texts` spells a live number as `x`.
    let length = |text: &String| {
        let unit = text.strip_prefix('-').unwrap_or(text).strip_prefix('x');
        unit.is_some_and(|unit| unit == "%" || unit.bytes().all(|b| b.is_ascii_alphabetic()))
    };
    let mut results = style_results(&value);
    results.all(
        |result| match crate::shorthands::texts(result, &body, &|_| false) {
            Some(constant) => constant.iter().all(one),
            None => crate::shorthands::texts(result, &body, &|e| e.is_some_and(number))
                .is_some_and(|live| live.iter().all(length)),
        },
    )
}

/// Whether an element has a `transform`, whose rows depend on what its `transition` names.
fn transforms(attrs: &[Attr], file: &contract_syntax::File) -> bool {
    let transform = |a: &Attr| a.name == "transform";
    attrs.iter().any(|a| {
        transform(a)
            || a.name == "class" && file.styles.iter().any(|s| s.attrs.iter().any(transform))
    })
}

/// Whether each result of a `flex` is a literal, or a derive that is one. Lowering needs the
/// text to split it into longhands.
fn literal_flex(value: &Expr, derives: &BTreeMap<&str, &Expr>, shadowed: &BTreeSet<&str>) -> bool {
    static EMPTY: BTreeSet<&str> = BTreeSet::new();
    crate::components_frames::scoped_style_results(value, &EMPTY).all(|(result, bound)| {
        let result = match result {
            Expr::Ident(id, _)
                if !shadowed.contains(id.as_str())
                    && !bound.iter().any(|&(b, _)| b == id.as_str()) =>
            {
                derives.get(id.as_str()).copied().unwrap_or(result)
            }
            _ => result,
        };
        matches!(result, Expr::Str(..) | Expr::Number(..))
    })
}

/// The most combinations of input values that one style's check tries.
const MAX_COMBINATIONS: usize = 64;

/// What the numeric styles of a component can read and still have a known set of values.
struct BoundedNumbers<'a> {
    cx: crate::cx::LowerCx,
    /// Each prop and state by its type.
    inputs: BTreeMap<&'a str, &'a contract_types::Ty>,
    /// Each derive in terms of `inputs`.
    derives: BTreeMap<String, Expr>,
}

impl<'a> BoundedNumbers<'a> {
    fn of(
        c: &'a Component,
        types: &'a contract_types::ComponentTypes,
        props: &BTreeMap<&'a str, &'a contract_types::Ty>,
    ) -> Self {
        let states = c.states.iter().map(|s| s.name.as_str()).zip(&types.slots);
        let mut inputs = props.clone();
        inputs.extend(states);
        let derives = contract_syntax::inline::resolved_derives(c).unwrap_or_default();
        let mut derives: BTreeMap<_, _> = derives
            .into_iter()
            .map(|(d, value)| (d.name.clone(), value))
            .collect();
        // Below a view binder, its name is another value.
        for (_, bound) in Node::walk(&c.view).flat_map(Node::scoped_child_lists) {
            for name in bound.iter() {
                inputs.remove(name);
                derives.remove(name);
            }
        }
        Self {
            cx: crate::cx::LowerCx::default(),
            inputs,
            derives,
        }
    }

    /// Check a number or pixel length for every value of the inputs it reads.
    /// Its results are constant, or its inputs are `bool`s and enums with few combinations.
    fn are_valid(
        &self,
        a: &Attr,
        input: &Expr,
        name: &str,
        rows: &[exact_kernel_style::StyleId],
        file: &contract_syntax::File,
        shapes: &contract_types::Shapes,
    ) -> bool {
        use contract_syntax::inline::subst_values;
        use contract_syntax::TemplatePart;
        use contract_types::Ty;
        let scope = contract_types::Scope::default();
        let (value, pixels) = match input {
            Expr::Template(parts, _) => match parts.as_slice() {
                [TemplatePart::Expr(inner), TemplatePart::Text(suffix)] if suffix == "px" => {
                    (inner, true)
                }
                _ => return false,
            },
            _ => (input, false),
        };
        let valid = |value: &Expr| {
            crate::keyframes::constant_number(value, &file.fns).is_some_and(|n| {
                if pixels && n < 0.0 {
                    return false;
                }
                // A bare line height is a multiplier. Check the length with its unit.
                let (value, ty) = if pixels {
                    (Expr::Str(format!("{n}px"), a.span), Ty::String)
                } else {
                    (Expr::Number(n, a.span), Ty::Number)
                };
                let literal = Attr {
                    name: name.to_owned(),
                    value,
                    ..a.clone()
                };
                crate::values::check_style_value(&self.cx, &literal, rows, &ty, &[], &scope, shapes)
                    .is_ok()
            })
        };
        let value = subst_values(value, &self.derives);
        if style_results(&value).all(valid) {
            return true;
        }
        let mut domains = BTreeMap::new();
        for e in value.walk() {
            let Expr::Ident(name, span) = e else {
                continue;
            };
            let domain: Vec<_> = match self.inputs.get(name.as_str()) {
                Some(Ty::Bool) => [false, true].map(|b| Expr::Bool(b, *span)).into(),
                Some(Ty::Enum(words)) if !words.is_empty() => {
                    let words = words.iter();
                    words.map(|w| Expr::Str(w.clone(), *span)).collect()
                }
                Some(_) => return false,
                // A name that the value itself binds; any other does not fold.
                None => continue,
            };
            domains.insert(name, domain);
        }
        let sizes = domains.values().map(Vec::len);
        let combinations = sizes.fold(1, usize::saturating_mul);
        combinations <= MAX_COMBINATIONS
            && (0..combinations).all(|mut nth| {
                let inputs = domains.iter().map(|(name, domain)| {
                    let value = domain[nth % domain.len()].clone();
                    nth /= domain.len();
                    ((*name).clone(), value)
                });
                valid(&subst_values(&value, &inputs.collect()))
            })
    }
}

/// Keep literals and bare names out of the expression cache.
#[derive(PartialEq, Eq, Hash)]
enum StyleLeaf<'a> {
    Number(u64),
    String(&'a str),
    Bool(bool),
    Ident(&'a str),
}

#[derive(Default)]
struct StyleParts {
    prepared: HashMap<*const Expr, Part>,
    #[cfg(test)]
    operand_walks: usize,
}

/// Zero the spans of a style value, and let each lifted name be the first one of its declaration.
/// The arms of a choice stay shared: `parts` holds the result for each one read before, by its
/// place in the expanded view. A whole copy of each value would weigh more than that view.
fn normalize_style<'a>(
    value: &mut Expr,
    parts: &mut StyleParts,
    lifted: &mut impl FnMut(&str) -> Option<&'a str>,
) {
    let (choice, span) = match value {
        Expr::Ternary(a, b, c, span) => ([a, b, c], span),
        Expr::Match {
            subject,
            some,
            none,
            span,
            ..
        } => ([subject, some, none], span),
        Expr::Number(_, span)
        | Expr::Str(_, span)
        | Expr::Bool(_, span)
        | Expr::None(span)
        | Expr::Hole(span) => {
            *span = Span::default();
            return;
        }
        Expr::Ident(name, span) => {
            *span = Span::default();
            if let Some(first) = lifted(name) {
                first.clone_into(name);
            }
            return;
        }
        _ => {
            #[cfg(test)]
            {
                parts.operand_walks += 1;
            }
            let nothing = Expr::None(Span::default());
            let operands = value.operands_mut();
            let operands: Vec<_> = operands
                .map(|e| std::mem::replace(e, nothing.clone()))
                .collect();
            value.visit_spans(&mut |span| *span = Span::default());
            for (place, mut operand) in value.operands_mut().zip(operands) {
                normalize_style(&mut operand, parts, lifted);
                *place = operand;
            }
            return;
        }
    };
    *span = Span::default();
    for part in choice {
        let key = std::ptr::from_ref(Part::as_ref(part));
        if let Some(seen) = parts.prepared.get(&key) {
            part.clone_from(seen);
            continue;
        }
        let mut own = Expr::clone(part);
        normalize_style(&mut own, parts, lifted);
        *part = Part::new(own);
        let before = parts.prepared.insert(key, part.clone());
        debug_assert!(before.is_none(), "a part is prepared once");
    }
}

#[test]
fn style_literals_need_no_operand_walks() {
    let at = Span::point(1, 1);
    let mut value = Expr::List(
        vec![
            Expr::Number(1.0, at),
            Expr::Str("red".into(), at),
            Expr::Bool(true, at),
            Expr::None(at),
            Expr::Hole(at),
        ]
        .into(),
        at,
    );
    let mut parts = StyleParts::default();
    normalize_style(&mut value, &mut parts, &mut |_| None);
    assert!(
        parts.operand_walks <= 1,
        "only the list has operands, but visited {} expressions",
        parts.operand_walks
    );
    assert!(value.walk().all(|expr| expr.span() == Span::default()));
}

/// Group expansions by their literals and names. Only equal expressions
/// share a check, even when different patterns fall in the same bucket.
fn style_bucket(value: &Expr) -> u64 {
    let mut hash = DefaultHasher::new();
    for e in value.walk() {
        discriminant(e).hash(&mut hash);
        match e {
            Expr::Number(n, _) => n.to_bits().hash(&mut hash),
            Expr::Bool(b, _) => b.hash(&mut hash),
            Expr::Str(s, _) | Expr::Ident(s, _) | Expr::Call(s, ..) | Expr::Member(_, s, _) => {
                s.hash(&mut hash)
            }
            Expr::Binary(op, ..) => discriminant(op).hash(&mut hash),
            Expr::Unary(op, ..) => discriminant(op).hash(&mut hash),
            _ => {}
        }
    }
    hash.finish()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct StyleCheck<'a> {
    attr: &'a str,
    written: bool,
    rows: &'static [exact_kernel_style::StyleId],
    shorthand: bool,
    site: Option<Span>,
}

/// Expansion can expose a literal symbol through a chain of props, a default or
/// a template. Keep its alias rewrite and validation at the image, and the ink of
/// a symbol whose role is computed. A computed source would also retain every icon
/// in the design for a literal file path.
fn image_needs_caller(value: &Expr, icons: bool) -> bool {
    style_results(value).any(|e| match e {
        Expr::Str(s, _) => icons || s.starts_with("symbol:"),
        Expr::Template(parts, _) => {
            icons
                || crate::symbols::symbol(e)
                || crate::symbols::constant(parts).is_some_and(|s| s.starts_with("symbol:"))
        }
        _ => false,
    })
}

pub(crate) fn expanded_input_refusals<'a>(
    file: &'a contract_syntax::File,
    types: &contract_types::Types,
    expanded: &'a contract_syntax::Expanded,
    mut candidates: StyleRows<'a>,
    mut images: BTreeMap<Span, (&'a str, bool)>,
    mut detail: Option<&mut crate::components_costs::Detail>,
    folding: impl FnOnce() -> Option<&'a exact_forma::Folding>,
    #[cfg(test)] work: &mut AdmissionWork,
) -> BTreeSet<&'a str> {
    let mut refused = BTreeSet::new();
    if candidates.is_empty() && images.is_empty() {
        return refused;
    }
    #[cfg(test)]
    {
        work.walks += 1;
    }
    let _phase = contract_syntax::progress::phase("inputs", || [("candidates", candidates.len())]);
    // Lowering declares these with the design, after admission: bind this file's own
    // profiles, axes and tokens, never what an earlier compile on this thread left.
    let _profiles = crate::color_profile::lint_scope(file);
    let mut cx = crate::cx::LowerCx::default();
    crate::theme::bind_axes(&mut cx, file);
    let folding = folding();
    let icons = folding.is_some_and(|f| !f.icons.is_empty());
    let (_theme, _) = crate::theme::lint_scope_folded(&mut cx, file, folding);
    let root = &expanded.root;
    let scope = types
        .component_scope(root, &types.components[0])
        .for_probe();
    // Use one representative name per typed declaration. A view binder or
    // another component's declaration can have the same written name.
    let has_lifted = crate::components_frames::has_lifted(expanded);
    let mut first_names = HashMap::new();
    let mut lifted = |name: &str| {
        use contract_types::Ref;
        if !has_lifted || !name.contains('#') {
            return None;
        }
        let (binding, ty) = scope.lookup(name)?;
        let (name, span) = match binding {
            Ref::Slot(i) => {
                let state = &root.states[i as usize];
                (&state.name, state.span)
            }
            Ref::Resource(i) => {
                let resource = &root.resources[i as usize];
                (&resource.name, resource.span)
            }
            Ref::Mutation(i) => {
                let mutation = &root.mutations[i as usize];
                (&mutation.name, mutation.span)
            }
            _ => return None,
        };
        let (first, first_ty) = first_names.entry(span).or_insert((name, ty));
        (*first_ty == ty).then_some(first.as_str())
    };
    let mut leaves = HashMap::new();
    let mut parts = StyleParts::default();
    let mut expressions: HashMap<(StyleCheck, u64), Vec<(Expr, bool)>> = HashMap::new();
    // Every candidate is checked against the same root scope and design. A second path
    // to a list supplies no new value, even when different parents draw it.
    for node in crate::repeats::held(expanded) {
        #[cfg(test)]
        {
            work.nodes += 1;
        }
        if let Node::Element {
            positional, span, ..
        } = node
        {
            if let Some((name, seen)) = images.get_mut(span) {
                *seen = true;
                if positional
                    .first()
                    .is_some_and(|value| image_needs_caller(value, icons))
                {
                    if let Some(trace) = detail.as_deref_mut() {
                        trace.block(name, trace.at("element", "image", *span));
                    }
                    refused.insert(*name);
                }
            }
        }
        let (Node::Element { attrs, .. } | Node::WithStyle { attrs, .. }) = node else {
            continue;
        };
        for a in attrs {
            let attr = a.name.as_str();
            let Some((name, rows, kind)) = candidates.get_mut(&(a.span, attr)) else {
                continue;
            };
            let (name, rows) = (*name, *rows);
            if refused.contains(name) {
                continue;
            }
            // A valid dimension such as `auto` can still leave a scroller unbounded.
            // Check every substitution before reusing a cached style verdict.
            if let StyleCheckKind::ScrollLimit { seen } = kind {
                *seen = true;
                let limits = |value: &Expr| {
                    let value = crate::labelled_by::untyped(value);
                    matches!(value, Expr::Str(..) | Expr::Number(..))
                        && crate::scroll_bounds::limits_height(value)
                };
                if !style_results(&a.value).all(limits) {
                    if let Some(trace) = detail.as_deref_mut() {
                        trace.attribute(name, a);
                    }
                    refused.insert(name);
                    continue;
                }
            }
            let shorthand = matches!(kind, StyleCheckKind::SchemeColour);
            let leaf = match &a.value {
                Expr::Number(n, _) => Some(StyleLeaf::Number(n.to_bits())),
                Expr::Str(s, _) => Some(StyleLeaf::String(s)),
                Expr::Bool(b, _) => Some(StyleLeaf::Bool(*b)),
                Expr::Ident(id, _) => Some(StyleLeaf::Ident(lifted(id).unwrap_or(id))),
                _ => None,
            };
            let key = StyleCheck {
                attr,
                written: a.written,
                rows,
                shorthand,
                site: (!types.shapes.site_independent(&a.value)).then_some(a.span),
            };
            let check = || {
                #[cfg(test)]
                {
                    work.style_checks += 1;
                }
                if shorthand {
                    return crate::values::scheme_colour(a, rows).is_err();
                }
                let ty = contract_types::infer(&a.value, &scope, &types.shapes)
                    .unwrap_or(contract_types::Ty::Unknown);
                let refuses = |a: &Attr, ty| {
                    crate::values::check_style_value(&cx, a, rows, ty, &[], &scope, &types.shapes)
                        .is_err()
                };
                // A shared page stops at a length that an expanded one ignores, such as
                // `${size}px` where the call gives a size below zero.
                let body = |name: &str| file.fns.iter().find(|f| f.name == name);
                let composed = |e: &Expr| {
                    crate::keyframes::computed_string(e, &|name| body(name).map(|f| (f, &f.body)))
                };
                refuses(a, &ty)
                    || style_results(&a.value).any(|result| {
                        composed(result).is_some_and(|text| {
                            let value = Expr::Str(text, result.span());
                            refuses(&Attr { value, ..a.clone() }, &contract_types::Ty::String)
                        })
                    })
            };
            // An invalid value keeps every component that uses it inline for diagnostics.
            let fails = if let Some(leaf) = leaf {
                *leaves.entry((key, leaf)).or_insert_with(check)
            } else {
                let mut value = a.value.clone();
                normalize_style(&mut value, &mut parts, &mut lifted);
                let seen = expressions.entry((key, style_bucket(&value))).or_default();
                #[cfg(test)]
                {
                    work.style_probes += seen.len();
                }
                let cached = seen
                    .iter()
                    .find(|(other, _)| *other == value)
                    .map(|(_, fails)| *fails);
                let fails = cached.unwrap_or_else(check);
                if cached.is_none() {
                    seen.push((value, fails));
                }
                fails
            };
            if fails {
                if let Some(trace) = detail.as_deref_mut() {
                    trace.attribute(name, a);
                }
                refused.insert(name);
            }
        }
    }
    #[cfg(test)]
    {
        work.style_parts += parts.prepared.len();
    }
    for (name, _, kind) in candidates.into_values() {
        if let StyleCheckKind::ScrollLimit { seen } = kind {
            if !seen || expanded.unexpanded.contains(name) {
                refused.insert(name);
            }
        }
    }
    for (name, seen) in images.into_values() {
        if !seen {
            refused.insert(name);
        }
    }
    refused
}
