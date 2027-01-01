use crate::{
    binding_name, catalog,
    code::{self, Value},
    node_bindings,
    support::{Field, Lower},
    vocab::PropId,
    AdmissionHost, BindingKey, Declaration, Links, RegionLinks, StyleColumn, STYLE_MASK,
};
use alloc::{format, string::String, vec, vec::Vec};
use exact_core::style_ir::literal as styles;
use exact_core::{
    launch::LaunchScene,
    layout_seam::{Constraints, LayoutKind},
    style_ir::{StyleOperand, StylePropId, StyleRule, StyleValue},
};
use exact_plan::bytecode::instructions_of;
use exact_plan::{BindingKind, BindingsRow, NodesId, NodesRow, Opcode, Plan, Stdlib, StrId};

/// Fallback in points for linking a grouped row before UIKit supplies
/// its inset (LLP 1263.004 D5).
pub const UIKIT_GROUPED_ROW_INSET: i32 = 20;

/// A full-width label or card that follows the controller's side margins.
pub fn grouped_margin(value: &str) -> bool {
    matches!(
        value,
        "-exact-grouped-card-inset" | "-exact-grouped-label-inset-edge"
    )
}

#[derive(PartialEq)]
pub(super) enum Binding {
    Text(StrId),
    NoLayout,
    Paint,
    Style(StylePropId, StyleValue),
    Linked(StylePropId, StyleValue),
    Clear(StylePropId),
}

/// Empty links, absolute app paths and URLs are valid. Only non-native hosts accept fragments.
#[inline]
pub fn href(s: &str) -> bool {
    s.is_empty()
        || (!cfg!(exact_native) && s.starts_with('#'))
        || (s.starts_with('/') && !s.starts_with("//"))
        || valid_href_scheme(s)
}

pub fn valid_href_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme.chars().enumerate().all(|(i, c)| {
                c.is_ascii_alphabetic() || (i > 0 && (c.is_ascii_digit() || "+-.".contains(c)))
            })
    })
}

// Restored or fetched strings can differ from the initial value.
fn may_supply(p: &Plan, b: &BindingsRow, test: impl Fn(&str) -> bool) -> bool {
    let mut found = false;
    !code::closed_string_words(p, b, |word| found |= test(word)) || found
}

/// Whether the position can be `fixed`, also behind a condition that only the page
/// can compute. Any other open position has a computed-style diagnostic.
pub fn fixed_position(p: &Plan, b: &BindingsRow) -> bool {
    const CHOICES: u32 = crate::STATEFUL | crate::POSITION_CHOICES | crate::GUARD_CALLS;
    if !b.is_style(crate::vocab::StyleId::PositionType) {
        return false;
    }
    if code::result_has(p, b.expr, |word| word == crate::support::WEB_POSITION) {
        return true;
    }
    let mut fixed = false;
    code::binding_closed_values_with::<CHOICES>(p, b, true, |value| {
        fixed |= value.as_str() == Some(crate::support::WEB_POSITION);
        Some(())
    })
    .is_some()
        && fixed
}

/// A position can come from a binding or from a menu or page that leaves the flow.
pub fn out_of_flow_binding(b: &BindingsRow) -> bool {
    use crate::vocab::{PropId, StyleId};
    b.is_style(StyleId::PositionType)
        || b.is_prop(PropId::MenuPlacement)
        || b.is_prop(PropId::NavigationSplit)
        || b.is_prop(PropId::NavigationKey)
}

/// The registry writer inspects plans even when its own host cannot draw fixed boxes.
pub fn uses_fixed(p: &Plan) -> bool {
    p.bindings.unique_iter().any(|b| fixed_position(p, &b))
}

/// Whether an alignment can be `safe` or `unsafe`. `justify-items` is CSS text: any case, and a
/// backslash can spell a letter.
pub fn uses_safe_alignment(p: &Plan) -> bool {
    use crate::vocab::StyleId::*;
    const ALIGNMENTS: [crate::vocab::StyleId; 5] = [
        JustifyContent,
        AlignContent,
        AlignItems,
        AlignSelf,
        JustifyItems,
    ];
    p.bindings.unique_iter().any(|b| {
        ALIGNMENTS.into_iter().any(|id| b.is_style(id))
            && may_supply(p, &b, |s| {
                s.contains('\\') || s.to_ascii_lowercase().contains("safe")
            })
    })
}

/// Whether a text can have `hyphens="auto"`.
pub fn divides_words(p: &Plan) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_style(crate::vocab::StyleId::Hyphens) && may_supply(p, &b, |s| s == "auto"))
}

/// Only external destinations need the URL launcher.
pub fn plan_uses_hrefs(p: &Plan) -> bool {
    let external = |s: &str| !s.is_empty() && (!s.starts_with('/') || s.starts_with("//"));
    p.bindings
        .unique_iter()
        .any(|b| b.is_prop(PropId::Href) && may_supply(p, &b, external))
}

/// Whether a link has a `target` and `known` takes each one that it can have.
fn targets(p: &Plan, node: &NodesRow, known: impl Fn(&str) -> bool) -> bool {
    node_bindings(p, node)
        .find(|b| b.is_prop(PropId::Target))
        .is_some_and(|b| !may_supply(p, &b, |word| !known(word)))
}

fn blank(target: &str) -> bool {
    target.eq_ignore_ascii_case("_blank")
}

/// Whether `known` takes the start of each address that a link can have. `unknown` answers for an
/// address that can start with anything.
fn leads(p: &Plan, node: &NodesRow, unknown: bool, known: impl Fn(&str) -> bool) -> bool {
    let href = node_bindings(p, node).find(|b| b.is_prop(PropId::Href));
    href.is_some_and(|b| {
        let mut all = true;
        // A link with an empty address does nothing.
        if code::closed_string_words(p, &b, |word| all &= word.is_empty() || known(word)) {
            return all;
        }
        literal_start(p, &b).map_or(unknown, known)
    })
}

/// Whether a link's `target` can only be `_blank` and its address only one that starts with one of
/// `schemes`. A host then opens it in the person's browser, as it does without a `target`.
pub fn opens_browser(p: &Plan, node: &NodesRow, schemes: &[&str]) -> bool {
    let on_the_web = |address: &str| schemes.iter().any(|scheme| address.starts_with(scheme));
    // Without routes, no address leads into the app.
    targets(p, node, blank) && leads(p, node, p.router.is_none(), on_the_web)
}

/// As [`opens_browser`], for a host that opens a page of the app in a window of its own. A link with
/// `window="new"`, `"reuse"` or `"auto"` names such a window and leads only to a page.
pub fn opens_apart(p: &Plan, node: &NodesRow, schemes: &[&str]) -> bool {
    if p.router.is_none() {
        return opens_browser(p, node, schemes);
    }
    let page = |address: &str| address.starts_with('/') && !address.starts_with("//");
    let known =
        |address: &str| page(address) || schemes.iter().any(|scheme| address.starts_with(scheme));
    let window = |target: &str| matches!(target, "_exact_new" | "_exact_reuse" | "_exact_auto");
    targets(p, node, blank) && leads(p, node, true, known)
        || targets(p, node, window) && leads(p, node, true, page)
}

/// Whether the element is the app's search tab and its `rel` says nothing else. A host that draws
/// the tab as written has nothing to add to it.
pub fn marks_search_tab(p: &Plan, node: &NodesRow) -> bool {
    let text = |id| {
        let bound = node_bindings(p, node).find(|b| b.is_prop(id))?;
        crate::native_tables::literal_string(p, bound.expr)
    };
    text(PropId::AccessibilityRole) == Some("tab") && text(PropId::Rel).is_some_and(rel_search)
}

/// Whether every word of a `rel` is `search`.
pub fn rel_search(rel: &str) -> bool {
    let mut words = rel.split_ascii_whitespace().peekable();
    words.peek().is_some() && words.all(|word| word.eq_ignore_ascii_case("search"))
}

/// The literal onto which the text joins its other values.
fn literal_start<'p>(p: &'p Plan, b: &BindingsRow) -> Option<&'p str> {
    use Opcode::{
        Add, Bool, Call, Concat, Div, Eq, Field, Ge, Gt, Jump, JumpIfFalse, Le, LoadBound,
        LoadDerive, LoadIndex, LoadItem, LoadLocal, LoadSlot, Lt, Mul, Ne, Neg, Not, Number, Rem,
        Return, Str, Sub,
    };
    let mut ops = instructions_of(p.code_at(b.expr)).flatten();
    let first = ops.next().filter(|op| op.op == Str)?;
    // The literal stays at the bottom of the stack until `Concat` takes it as the left side.
    let mut above = 0usize;
    for op in ops {
        let (taken, left) = match op.op {
            Str | Bool | Number | LoadSlot | LoadDerive | LoadItem | LoadIndex | LoadBound
            | LoadLocal => (0, 1),
            Field | Not | Neg => (1, 1),
            Eq | Ne | Lt | Le | Gt | Ge | Add | Sub | Mul | Div | Rem => (2, 1),
            Call => (Stdlib::from_wire(op.args[0] as u8)?.arity(), 1),
            // The second arm of a choice leaves its value in place of the first.
            Concat | JumpIfFalse | Jump => (1, 0),
            Return => return (above == 0).then(|| p.str(StrId(first.args[0] as u32))),
            _ => return None,
        };
        above = above.checked_sub(taken)? + left;
    }
    None
}

/// An explicit role takes precedence over the role implied by a nonempty href.
pub fn plan_uses_link_role(p: &Plan) -> bool {
    let link = |word: &str, implicit| {
        role_token(word).map_or(implicit, |t| t.eq_ignore_ascii_case("link"))
    };
    p.nodes.iter().any(|n| {
        let property = |id| node_bindings(p, &n).filter(|b| b.is_prop(id)).last();
        let href = property(PropId::Href);
        let role = property(PropId::AccessibilityRole);
        let choices = |b| code::tested_strings::<true>(p, b);
        // Only pair arms that read the same settled Boolean on this node.
        if let (Some((Some(x), urls)), Some((Some(y), roles))) = (
            href.as_ref().and_then(choices),
            role.as_ref().and_then(choices),
        ) {
            if x == y {
                return (0..2).any(|i| link(roles[i].1, !urls[i].1.is_empty()));
            }
        }
        let implicit = href.is_some_and(|b| may_supply(p, &b, |s| !s.is_empty()));
        role.map_or(implicit, |b| may_supply(p, &b, |s| link(s, implicit)))
    })
}

/// First authored role recognized by the scene catalogue.
fn role_token(word: &str) -> Option<&str> {
    word.split_ascii_whitespace().find(|token| {
        catalog::ROLES
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(token))
    })
}

/// Whether this catalogue accepts the named value on the first revision.
#[inline(never)]
pub(super) fn first_word(rule: Lower, word: &str) -> bool {
    use exact_core::scene_delta::StringProperty;
    match rule {
        Lower::Property(Field::Role) => word.trim().is_empty() || role_token(word).is_some(),
        Lower::Property(Field::String(StringProperty::NavigationBar)) if cfg!(exact_native) => {
            exact_core::scene_delta::Properties::navigation_mode(word).is_ok()
        }
        _ => true,
    }
}

pub(super) fn binding<const SELECT: u32>(
    plan: &Plan,
    binding: &BindingsRow,
    rule: Lower,
    v: Value,
    links: Links,
) -> Option<Binding> {
    let names = links.styles.and_then(|s| s.named);
    binding_in::<SELECT>(plan, binding, rule, v, links, names)
}

/// A literal's binding where the literal parser holds `names`: a product's own named
/// styles' link, or every link where a plan is read to generate one.
fn binding_in<const SELECT: u32>(
    plan: &Plan,
    binding: &BindingsRow,
    rule: Lower,
    v: Value,
    links: Links,
    names: Option<exact_core::style_ir::named::NamedStyles>,
) -> Option<Binding> {
    let styles = links.styles.map(|s| s.parse);
    match (rule, v) {
        (Lower::Property(Field::Heading), Value::Number(n)) if crate::field::valid_level(n) => {
            Some(Binding::NoLayout)
        }
        (
            Lower::Property(Field::String(exact_core::scene_delta::StringProperty::Href)),
            Value::Str(s),
        ) => href(plan.str(s)).then_some(Binding::NoLayout),
        (_, Value::Str(s))
            if SELECT & crate::PROPERTY_WORDS != 0 && !first_word(rule, plan.str(s)) =>
        {
            None
        }
        (Lower::ControlType, Value::Str(_)) => Some(Binding::NoLayout),
        (Lower::Property(Field::Role | Field::String(_)), Value::Str(_)) => Some(Binding::NoLayout),
        (Lower::Metadata, _) if SELECT & crate::LISTS != 0 => Some(Binding::NoLayout),
        // A style row another host honours: its literal is held by the plan and read by
        // nothing here.
        (Lower::Metadata, _)
            if binding.kind == BindingKind::Style || crate::support::noted(binding) =>
        {
            Some(Binding::NoLayout)
        }
        (Lower::Property(Field::Text), Value::Str(s)) => Some(Binding::Text(s)),
        // A literal of the column's kind, as the current engine's rule for a property
        // value takes it: a number is also a string, and an integer has no fraction.
        (Lower::Column(_, kind), v) if SELECT & crate::CARRIED != 0 => {
            use exact_core::scene_delta::columns::Kind;
            match (kind, v) {
                (Kind::Str, Value::Str(_) | Value::Number(_))
                | (Kind::Bool, Value::Bool(_))
                | (Kind::Float, Value::Number(_)) => Some(Binding::NoLayout),
                (Kind::Int, Value::Number(n))
                    if crate::vocab::f64_fract_is_zero(n)
                        && n >= i64::MIN as f64
                        && n < -(i64::MIN as f64) =>
                {
                    Some(Binding::NoLayout)
                }
                _ => None,
            }
        }
        (Lower::PlaceholderColour, Value::Str(s)) if SELECT & STYLE_MASK != 0 => {
            let raw = exact_plan::Value::str(plan.str(s));
            let value = resolve_theme_literal(plan, binding, &links, raw);
            let decl = styles?(plan, binding, &value)?;
            matches!(decl.in_modes()[0], Declaration::PlaceholderColour(_))
                .then_some(Binding::NoLayout)
        }
        (Lower::Paint(_), _) if SELECT & STYLE_MASK != 0 => {
            let value = crate::literal_value(plan, binding)?;
            let value = resolve_theme_literal(plan, binding, &links, value);
            let decl = links
                .styles
                .and_then(|s| s.metric?(plan, binding, &value, links.style_column?))
                .or_else(|| styles?(plan, binding, &value))?;
            Some(match &decl.in_modes()[0] {
                Declaration::Palette(_)
                | Declaration::Gradient(_)
                | Declaration::Shadows(_)
                | Declaration::Timeline(_)
                | Declaration::KeyframeAnims(_)
                | Declaration::Paint(_) => Binding::Paint,
                #[cfg(any(not(exact_core_product), exact_vectors))]
                Declaration::Dashes(_) => Binding::Paint,
                #[cfg(any(not(exact_core_product), exact_box_transforms))]
                Declaration::TransformList(_) => Binding::Paint,
                #[cfg(not(exact_core_no_std))]
                Declaration::Transition(_) => Binding::NoLayout,
                Declaration::EmptyShadow | Declaration::EmptyAnim(_) | Declaration::Clear => {
                    Binding::NoLayout
                }
                _ => return None,
            })
        }
        (Lower::Style(id), _) if id.grid_template() && links.styles?.grid.is_none() => None,
        (Lower::Style(id), v) if SELECT & STYLE_MASK != 0 => {
            // A line-height token can name a number. The linked parser needs its type.
            let theme = links.theme.filter(|_| id != StylePropId::LINE_HEIGHT);
            let value = match v {
                Value::Bool(b) => styles::Literal::Bool(b),
                Value::Number(n) => styles::Literal::Number(n),
                Value::Str(s) => {
                    let raw = plan.str(s);
                    let named = theme.and_then(|t| {
                        if id == StylePropId::FIELD_SIZING
                            || crate::theme::follows_accent(&links, plan, raw)
                        {
                            None
                        } else if t.contextual {
                            crate::theme::token(plan, raw, true)
                        } else if id == StylePropId::COLOR {
                            // Only scalar colours resolve again at mount. Other tokens need a linked declaration.
                            crate::theme::colour(plan, raw).map(|text| (0, text))
                        } else {
                            crate::theme::fixed_scalar(plan, raw)
                        }
                    });
                    named.map_or(styles::Literal::Str(raw), |token| {
                        crate::theme::literal(token, crate::theme::takes_number(binding.id))
                    })
                }
            };
            if let Some(v) = styles::value_in(id, value, names) {
                return Some(Binding::Style(id, v));
            }
            if id == StylePropId::FONT_FAMILY {
                match value {
                    styles::Literal::Number(n)
                        if n.is_finite()
                            && crate::vocab::f64_fract_is_zero(n)
                            && n >= 0.0
                            && (n as usize) < plan.stacks.len() =>
                    {
                        return Some(Binding::Linked(id, StyleValue::Keyword(n as u16)));
                    }
                    styles::Literal::Str(s) => {
                        let raw = |s| crate::theme::font_family_stack(plan, s);
                        let index = match theme {
                            Some(t) if t.contextual => raw((t.colour)(plan, s).unwrap_or(s)),
                            Some(_) => crate::theme::family(plan, s).or_else(|| raw(s)),
                            None => raw(s),
                        };
                        if let Some(idx) = index {
                            return Some(Binding::Linked(id, StyleValue::Keyword(idx)));
                        }
                    }
                    _ => {}
                }
            }
            let mut original = crate::literal_value(plan, binding)?;
            if theme.is_some() {
                original = resolve_theme_literal(plan, binding, &links, original);
            }
            // The controller supplies outer margins separately. Inside a card
            // the cell and its separator share the platform's text inset.
            let grouped = !binding.written
                && original.as_str().is_some_and(|s| {
                    s.starts_with("-exact-grouped-row-inset")
                        || matches!(
                            s,
                            "-exact-grouped-row-padding-end" | "-exact-grouped-label-inset"
                        )
                });
            let column = if !binding.written
                && links.style_column == Some(StyleColumn::Web)
                && links.admission_host() == AdmissionHost::UIKit
                && (id == StylePropId::FONT_SIZE
                    || grouped
                    || original.as_str() == Some("-exact-grouped-list-bottom"))
            {
                Some(StyleColumn::Ios)
            } else {
                links.style_column
            };
            let decl = links
                .styles
                .and_then(|s| s.metric?(plan, binding, &original, column?))
                .or_else(|| styles?(plan, binding, &original))?;
            // Static products link the default length before a host exists. Replace only
            // its row component, retaining any explicit cardInset in the linked sum.
            let decl = match (decl, links.uikit_row_inset) {
                // UIKit paints these separators inside the grouped row allocation.
                (Declaration::Set(StyleValue::Factor(width)), _)
                    if !binding.written
                        && id.border_width_side().is_some()
                        && original.as_str() == Some("-exact-grouped-edge-width")
                        && links.admission_host() == AdmissionHost::UIKit =>
                {
                    Declaration::Set(StyleValue::OverlayWidth(width))
                }
                (Declaration::Set(value), Some(insets))
                    if !binding.written && original.as_str().is_some_and(grouped_margin) =>
                {
                    let outer = i32::from(insets.outer);
                    Declaration::Set(match (id, value) {
                        (StylePropId::PAD_LEFT | StylePropId::PAD_RIGHT, _) => {
                            StyleValue::ControllerPadding(outer, 0)
                        }
                        (StylePropId::MARGIN_LEFT | StylePropId::MARGIN_RIGHT, _) => {
                            StyleValue::ControllerMargin(outer)
                        }
                        _ => value,
                    })
                }
                (Declaration::Set(value), Some(insets))
                    if grouped && column == Some(StyleColumn::Ios) =>
                {
                    let inner = i32::from(insets.inner);
                    Declaration::Set(match value {
                        StyleValue::ControllerPadding(_, _) => {
                            StyleValue::ControllerPadding(i32::from(insets.outer), inner)
                        }
                        StyleValue::ReadableInset(_) => StyleValue::ReadableInset(inner),
                        _ => {
                            let fixed = value.length(0).ok()?? - UIKIT_GROUPED_ROW_INSET * 64;
                            StyleValue::Length(fixed.checked_add(inner)?)
                        }
                    })
                }
                (decl, _) => decl,
            };
            match decl {
                Declaration::Set(v) if links.styles?.missing_environment(id, v).is_some() => None,
                Declaration::Set(v) => Some(Binding::Linked(id, v)),
                Declaration::Clear => Some(Binding::Clear(id)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A literal beyond the scalar parser is compiled into the node's style program,
/// including on an otherwise stateful mount. Settlement has no parser to run for it.
pub fn linked_literal(p: &Plan, b: &BindingsRow, links: Links) -> Option<StyleValue> {
    match linked_declaration(p, b, links)? {
        Declaration::Set(value) => Some(value),
        _ => None,
    }
}

/// The generator needs a parse arm for a clear even when the row reads it directly.
pub fn linked_declaration(p: &Plan, b: &BindingsRow, links: Links) -> Option<Declaration> {
    if b.kind != BindingKind::Style {
        return None;
    }
    let rule @ Lower::Style(_) = crate::rule_of(b, None)? else {
        return None;
    };
    let v = code::Scan::scalar(&p.code_at(b.expr))?;
    match binding::<{ crate::STYLED }>(p, b, rule, v, links)? {
        Binding::Linked(_, v) => Some(Declaration::Set(v)),
        Binding::Clear(_) => Some(Declaration::Clear),
        _ => None,
    }
}

/// Whether a style declaration can name a text style: a literal that is one, as a mount
/// reads it, or a closed alternative of a computed one. A product whose plan has such a
/// declaration links the named styles' reader, and no other product does.
pub fn names_text_style(p: &Plan, b: &BindingsRow, links: Links) -> bool {
    if b.kind != BindingKind::Style || b.id != crate::vocab::StyleId::FontSize as u16 {
        return false;
    }
    let rule = Lower::Style(StylePropId::FONT_SIZE);
    match code::Scan::default().literal(&p.code_at(b.expr)) {
        Ok(v) => {
            // Every link is held here: this decides whether the product links the names.
            let names = Some(exact_core::style_ir::named::NAMED_STYLES);
            match binding_in::<{ crate::STYLED }>(p, b, rule, v, links, names) {
                Some(Binding::Style(_, v) | Binding::Linked(_, v)) => v.is_text_style(),
                _ => false,
            }
        }
        Err(_) => links
            .styles
            .is_some_and(|s| crate::computed::names_style(p, b, s.parse)),
    }
}

pub(super) fn scene<'a, const SELECT: u32>(
    p: &'a Plan,
    space: Constraints,
    lookup: impl Fn(&str) -> Option<Lower>,
    links: Links,
    defer_properties: bool,
    nodes: &[NodesId],
) -> Result<LaunchScene<'a>, String> {
    let mut indices = vec![0; p.nodes.len()];
    let mut launch = LaunchScene::new(space);
    #[cfg(exact_fixed_boxes)]
    let fixed = SELECT & STYLE_MASK != 0 && links.measures_fixed(p);
    for (index, &id) in nodes.iter().enumerate() {
        let n = p.node(id);
        let key = super::ordinal("node", catalog::NODES, n.node_type.into());
        let kind = match lookup(&key) {
            Some(Lower::Node(kind)) => kind,
            _ if links.property_mask & crate::CONTROLS != 0 => LayoutKind::Container,
            // The row another host has, so that definitions take no room in an authored test.
            _ if links.columns.is_some_and(crate::ColumnLink::authored) => {
                match crate::support::node(n.node_type) {
                    Some(Lower::Node(kind)) => kind,
                    _ => LayoutKind::Container,
                }
            }
            _ => return Err(key),
        };
        indices[id.0 as usize] = index as u32;
        let parent = n.parent.map(|p| indices[p.0 as usize]);
        let mut text = None;
        let mut rules = vec![StyleRule::initial_content_box()];
        if SELECT & crate::PROPERTY_WORDS != 0 {
            crate::tags::defaults::<false>(p, &n, &mut rules);
        }
        #[cfg(exact_fixed_boxes)]
        if fixed && crate::tags::contains_fixed(p, &n) {
            crate::tags::implied(
                &mut rules,
                StylePropId::FIXED_CONTAINER,
                StyleValue::Keyword(1),
            );
        }
        for binding_id in n.bindings.iter() {
            let b = p.binding(binding_id);
            if defer_properties
                || crate::support::browser_only(&b)
                || SELECT & crate::LISTS != 0 && crate::implicit_control_size(&b)
            {
                continue;
            }
            let key = binding_name(&b);
            let v = code::Scan::default()
                .literal(&p.code_at(b.expr))
                .map_err(|e| match e {
                    code::ExpressionError::Opcode(op) => format!("translation lacks opcode.{op:?}"),
                    code::ExpressionError::Shape => format!("invalid literal expression for {key}"),
                })?;
            match lookup(&key)
                .and_then(|rule| binding::<SELECT>(p, &b, rule, v, links))
                .or_else(|| {
                    // An authored test leaves a style that it cannot read at its initial value.
                    (links.property_mask & crate::CONTROLS != 0
                        || links.columns.is_some_and(crate::ColumnLink::authored))
                    .then_some(Binding::NoLayout)
                })
                .ok_or(key)?
            {
                Binding::NoLayout | Binding::Paint => {}
                Binding::Clear(property) => rules.retain(|r| r.property != property),
                Binding::Text(s) => text = Some(s),
                Binding::Style(property, value) | Binding::Linked(property, value) => {
                    rules.push(StyleRule {
                        selector: Default::default(),
                        specificity: 0,
                        order: rules.len() as u32,
                        property,
                        operand: StyleOperand::binding(value, b.written),
                    })
                }
            }
        }
        if SELECT & crate::LISTS != 0 && links.property_mask & crate::LISTS != 0 {
            crate::lists::cells::rules(p, id, &links, &mut rules);
        }
        let kind = if let Some(progress) = crate::sites::progress(p, &n) {
            progress
        } else if let Some(control) = crate::sites::control_box(p, &n) {
            control
        } else if let Some(view) = crate::sites::view_kind(p, &n) {
            view
        } else {
            match kind {
                LayoutKind::Text
                    if links.property_mask & crate::CONTROLS != 0
                        && nodes.iter().any(|&other| p.node(other).parent == Some(id))
                        && !crate::sites::literal_prop(
                            p,
                            &n,
                            crate::vocab::PropId::SemanticTag,
                        )
                        .is_some_and(|tag| p.str(tag) == "time") =>
                {
                    LayoutKind::Container
                }
                LayoutKind::Text if text.is_none() => LayoutKind::AbsentText,
                _ if crate::sites::button(p, &n) => LayoutKind::Button,
                _ if crate::sites::button_box(p, &n) => LayoutKind::ButtonBox,
                _ => kind,
            }
        };
        launch
            .push(kind, parent, text.map_or("", |id| p.str(id)), &rules)
            .map_err(|e| format!("style: {e:?}"))?;
    }
    launch
        .check()
        .map_err(|e| format!("core descriptor: {e:?}"))
}

fn resolve_theme_literal(
    plan: &Plan,
    binding: &BindingsRow,
    links: &Links,
    value: exact_plan::Value,
) -> exact_plan::Value {
    let kept = |name| crate::theme::follows_accent(links, plan, name);
    match links.theme {
        Some(t) if !value.as_str().is_some_and(kept) => {
            (t.themed)(plan, &[], Field::HostStyle(binding.id), value)
        }
        _ => value,
    }
}

/// Parents precede children, with siblings in declared order on the validated plan.
pub fn mount_order(p: &Plan, regions: Option<RegionLinks>) -> Vec<NodesId> {
    schedule(p, regions).0
}
/// The marker follows the first `cut` static mounts, before any trailing sibling.
/// Only the region link computes an interval; admission has refused a plan with a
/// region and none.
pub(super) fn schedule(
    p: &Plan,
    regions: Option<RegionLinks>,
) -> (Vec<NodesId>, Option<(NodesId, usize)>) {
    let span = regions.and_then(|r| (r.interval)(p));
    let nodes = p
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.arm.is_none())
        .map(|(i, n)| (NodesId(i as u32), n.parent, n.order));
    exact_core::keyed::schedule::schedule(nodes, span)
}
