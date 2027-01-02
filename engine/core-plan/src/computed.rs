//! Settlement selects a prepared declaration for closed alternatives. Only open
//! bindings parse their evaluated values at runtime.
use crate::sites::{node_bindings, BindingKey};
use crate::{
    code::guarded_values, paint::PaintRows, support::Field, StyleColumn, DISPLAY_TOGGLE,
    GUARD_CALLS, OPTIONAL_DISPLAY,
};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{borrow::ToOwned, boxed::Box, format, string::String, vec::Vec};
use exact_core::{
    layout_seam::{LayoutDriver, LayoutKind},
    style_ir::{literal, StyleOperand, StylePropId as P, StyleValue},
    CoreFault, SlotId, Turn,
};
use exact_plan::{ArmsId, BindingKind, BindingsId, BindingsRow, NodesRow, Plan, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Declaration {
    Set(StyleValue),
    Clear,
    EmptyShadow,
    Palette(crate::paint::Palette),
    #[cfg(any(not(exact_core_product), exact_vectors))]
    Dashes(crate::paint::Dashes),
    Shadows(crate::paint::ShadowList),
    Gradient(Option<crate::paint::Gradient>),
    EmptyAnim(bool),
    #[cfg(not(exact_core_no_std))]
    Transition(crate::presentation::CssList),
    KeyframeAnims(crate::paint::AnimList),
    /// The text of a box's `transform` list.
    #[cfg(any(not(exact_core_product), exact_box_transforms))]
    TransformList(alloc::sync::Arc<crate::paint::BoxList>),
    Timeline(crate::paint::Timeline),
    Paint(crate::paint::PaintOp),
    PlaceholderColour([u32; 2]),
    /// A paint that reads a colour some mode changes.
    #[cfg(exact_theme_modes)]
    Moded(Box<crate::modes::Moded>),
    Invalid(String),
    /// An open height that must refuse the turn if selected.
    MalformedHeight,
}

type Binding = Box<dyn BoundStyle>;
/// Bind a style for the node it is mounted at, or without one to ask whether it can be bound.
pub type Bind = fn(&Plan, &BindingsRow, StyleLink, Option<Mounted<'_>>) -> Option<Binding>;

/// The node of a mounted style, and whether the plan has a dataset, which the first height
/// that needs the answer looks up for the whole mount.
#[derive(Clone, Copy)]
pub struct Mounted<'a> {
    pub(crate) node: &'a NodesRow,
    pub(crate) datasets: &'a core::cell::OnceCell<bool>,
}

pub type StyleLink = fn(&Plan, &BindingsRow, &Value) -> Option<Declaration>;
pub type BlockGuard =
    fn(&Plan, &dyn Fn(BindingsId) -> Option<bool>, Option<StyleColumn>, &mut dyn FnMut(BindingsId));

/// The generated product supplies the parser's answers for its own wire rows. Only
/// a product with a dynamic declaration takes the evaluator for a bound style.
#[derive(Clone, Copy)]
pub struct StyleUnit {
    pub borders: Option<exact_core::layout_seam::BorderReader>,
    /// Check flow and slot scope only for bindings that can select block layout.
    pub block: Option<BlockGuard>,
    /// Check display and filter guard inputs in their mounted frame.
    pub display_scope: Option<fn(&mut crate::DisplayScope<'_>, &NodesRow, &BindingsRow) -> bool>,
    pub grid: Option<GridLink>,
    pub offsets: Option<&'static crate::OffsetLink>,
    pub math: Option<TypographyLink>,
    pub font_math: Option<exact_core::layout_seam::FontResolver>,
    pub typography: Option<TypographyLink>,
    pub insets: Option<fn(&mut exact_core::CoreSession, [i32; 4])>,
    /// The reader of the named text styles' rows: present exactly when a declaration of
    /// the plan can name one, and the only name of the rows a product holds. Admission
    /// refuses a literal that names one without it. A computed alternative is parsed by
    /// the product's own `parse`, which lists a named one only beside this reader, so a
    /// session asked for one without it has another plan's links and refuses the turn.
    pub named: Option<exact_core::style_ir::named::NamedStyles>,
    pub metric: Option<fn(&Plan, &BindingsRow, &Value, StyleColumn) -> Option<Declaration>>,
    pub baked: Option<crate::baked::Prepare>,
    pub paint: Option<&'static crate::paint::PaintUnit>,
    pub parse: StyleLink,
    /// The selected readers for non-enumerated line heights.
    pub line_height: Option<LineHeights>,
    pub bind: Option<Bind>,
}

/// The function pointer keeps template evaluation and dynamic binding out of
/// products without non-enumerated line heights. Only open bindings need the unit scan.
#[derive(Clone, Copy)]
pub struct LineHeights {
    pub(crate) open: Option<StyleLink>,
    prepare: fn(&StyleUnit, &Plan, &BindingsRow, Option<StyleColumn>, bool) -> Option<Binding>,
}

impl LineHeights {
    pub const FIXED: Self = Self {
        open: None,
        prepare: StyleUnit::prepare_height::<false, false, true>,
    };
    /// Live lengths without any action fragments to verify at admission.
    pub const PLAIN_NO_WRITERS: Self = Self {
        prepare: StyleUnit::prepare_height::<false, false, true>,
        ..Self::PLAIN
    };
    pub const PLAIN: Self = Self {
        open: Some(|_, _, v| open_line_height(v)),
        prepare: StyleUnit::prepare_height::<true, false, true>,
    };
    pub const fn with_theme(reader: StyleLink) -> Self {
        Self {
            open: Some(reader),
            prepare: StyleUnit::prepare_height::<true, true, false>,
        }
    }
    pub const THEMED: Self = Self {
        open: Some(themed_line_height),
        prepare: StyleUnit::prepare_height::<true, true, true>,
    };
    pub fn needs_theme(p: &Plan) -> bool {
        p.theme.iter().any(|row| matches!(row.kind, 1 | 2))
    }
}

pub type TypographyLink = fn(Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String>;

/// The explicit tracks used by both plan admission and the layout driver.
#[derive(Clone, Copy)]
pub struct GridLink {
    pub guard_in_scope: Option<fn(&Plan, Option<ArmsId>, ArmsId) -> bool>,
    pub configure: fn(&Plan, Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String>,
    pub tracks: fn(&Plan, &BindingsRow) -> Option<usize>,
}

/// All declarations use the scalar layout operands. No parser or mount table is needed.
pub const SCALAR_STYLES: StyleUnit = StyleUnit {
    borders: None,
    block: None,
    display_scope: None,
    grid: None,
    offsets: None,
    math: None,
    font_math: None,
    typography: None,
    insets: None,
    named: None,
    metric: None,
    baked: None,
    paint: None,
    bind: None,
    line_height: None,
    parse: |_, _, _| None,
};
impl StyleUnit {
    pub(crate) fn missing_environment(&self, prop: P, value: StyleValue) -> Option<&'static str> {
        match value {
            StyleValue::Rem(_) if self.named.is_none() => Some("style.body-unlinked"),
            StyleValue::Inset(_) if self.insets.is_none() => Some("style.inset-unlinked"),
            StyleValue::Math(_) | StyleValue::MathPx(..)
                if prop.font_math() && (self.font_math.is_none() || self.insets.is_none()) =>
            {
                Some("style.font-calculation-unlinked")
            }
            _ => None,
        }
    }

    pub(crate) fn prepare(
        &self,
        p: &Plan,
        b: &BindingsRow,
        paint: bool,
        at: Option<Mounted<'_>>,
        column: Option<StyleColumn>,
    ) -> Option<Binding> {
        let bind = (if paint { self.paint?.bind } else { self.bind })?;
        if !paint && b.id == crate::vocab::StyleId::LineHeight as u16 {
            if let Some(readers) = self.line_height {
                return (readers.prepare)(self, p, b, column, false);
            }
        }
        bind(p, b, self.parse, at)
    }

    pub(crate) fn reader(
        &self,
        column: Option<StyleColumn>,
    ) -> impl Fn(&Plan, &BindingsRow, &Value) -> Option<Declaration> + use<> {
        let (metric, parse) = (self.metric, self.parse);
        move |p, b, v| {
            if b.is_style(crate::vocab::StyleId::LineHeight) {
                if let Some(d) = column.and_then(|c| metric?(p, b, v, c)) {
                    return Some(d);
                }
            }
            parse(p, b, v)
        }
    }

    pub(crate) fn region_height(
        &self,
        p: &Plan,
        b: &BindingsRow,
        column: Option<StyleColumn>,
    ) -> Option<Binding> {
        self.baked?;
        (self.line_height?.prepare)(self, p, b, column, true)
    }

    fn prepare_height<const WRITERS: bool, const THEMED: bool, const LINKED: bool>(
        &self,
        p: &Plan,
        b: &BindingsRow,
        column: Option<StyleColumn>,
        regional: bool,
    ) -> Option<Binding> {
        let parse = self.reader(column);
        let (known, closed) = LineHeights::choices::<WRITERS>(p, b)?;
        let mut forms = Alternatives::default();
        for (v, initial) in known {
            let Some(d) = parse(p, b, &v).or_else(|| (self.line_height?.open?)(p, b, &v)) else {
                // Settings may replace a direct default. For later writes the
                // product must distinguish a refused value from a missing link.
                if !closed && if initial { !regional } else { !LINKED } {
                    continue;
                }
                return None;
            };
            match d {
                Declaration::Set(v) if self.missing_environment(P::LINE_HEIGHT, v).is_none() => {}
                Declaration::Clear => {}
                // A row needs its default and every closed alternative at mount.
                Declaration::Invalid(_) if !regional || !initial => {}
                Declaration::MalformedHeight if !closed && (!regional || !initial) => {}
                _ => return None,
            }
            if closed {
                forms.insert(v, d)?;
            }
        }
        if closed {
            return Some(Box::new(forms));
        }
        if self.line_height?.open.is_none()
            || (!THEMED && LineHeights::needs_theme(p))
            || (self.named.is_none() && may_return_unit(p, b, "rem"))
        {
            return None;
        }
        Some(Box::new(DynamicStyle {
            binding: *b,
            parse,
            open_height: self.line_height?.open,
            tracked: None,
        }))
    }
}

/// The destination and diagnostics for one bound declaration.
pub struct StyleWrite<'a, 'turn> {
    pub plan: &'a Plan,
    pub paint: Option<&'a PaintRows>,
    pub turn: &'a mut Turn<'turn>,
    pub site: SlotId,
    pub field: Field,
    pub journal: &'a mut Vec<String>,
    pub view: u32,
}

pub trait BoundStyle {
    fn publish(&self, value: &Value, write: StyleWrite<'_, '_>) -> Result<(), CoreFault>;
}
// A product selecting both ordinary and physical-edge bindings keeps each link root.
#[inline(never)]
pub fn bind_style(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    at: Option<Mounted<'_>>,
) -> Option<Binding> {
    bind_selected_style::<0>(p, b, parse, at)
}

/// Bind closed alternatives using the product's selected style proofs.
pub fn bind_selected_style<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<Mounted<'_>>,
) -> Option<Binding> {
    Some(Box::new(alternatives::<SELECT>(p, b, parse)?))
}

/// [`bind_style`] for a product whose plan has a guard that makes a call of the admission
/// table's `guards` block ([`crate::guard_calls`]).
#[inline(never)]
pub fn bind_guarded_style(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    at: Option<Mounted<'_>>,
) -> Option<Binding> {
    bind_selected_style::<GUARD_CALLS>(p, b, parse, at)
}

pub fn needs_guard_calls(p: &Plan, b: &BindingsRow) -> bool {
    if b.is_style(crate::vocab::StyleId::Filter) {
        return crate::paint::filter_calls(p, b)
            && guarded_values::<GUARD_CALLS>(p, b, |_| Some(())).is_some();
    }
    inline_guard_calls(p, b)
}

pub(crate) fn inline_guard_calls(p: &Plan, b: &BindingsRow) -> bool {
    b.kind == BindingKind::Style
        && crate::code::closed_values(p, b, |_| Some(())).is_none()
        && guarded_values::<GUARD_CALLS>(p, b, |_| Some(())).is_some()
}

/// Select the guard reader for calls in closed style choices. A filter
/// can also read the result of a call made by one of its inputs.
pub fn guard_calls(p: &Plan) -> u32 {
    if p.bindings.unique_iter().any(|b| needs_guard_calls(p, &b)) {
        GUARD_CALLS
    } else {
        0
    }
}

#[derive(Default)]
pub(crate) struct Alternatives {
    none: Option<Declaration>,
    numbers: BTreeMap<u64, Declaration>,
    strings: BTreeMap<String, Declaration>,
}

/// Whether an open (unbounded) runtime style expression can be parsed dynamically by
/// the dynamic style link (`exact_core_link::parse_style`). Display, overflow, grid
/// templates, and shorthand keep closed admission so layout solver selection stays exact.
pub fn open_style_supported(p: P) -> bool {
    Declaration::supports_box_value(p)
        || matches!(
            p,
            P::COLOR
                | P::FONT_SIZE
                | P::LINE_HEIGHT
                | P::FONT_STYLE
                | P::FONT_FAMILY
                | P::FONT_VARIANT_NUMERIC
                | P::FONT_VARIANT_CAPS
                | P::SYMBOL_VARIANT
                | P::ALLOWS_TIGHTENING
                | P::MAX_TEXT_SIZE
                | P::TEXT_DECORATION_COLOR
                | P::WEIGHT
                | P::TEXT_ALIGN
                | P::DIRECTION
                | P::POINTER_EVENTS
                | P::SCROLLBAR_WIDTH
                | P::OVERSCROLL_BEHAVIOR_Y
                | P::SCROLL_SNAP_TYPE
                | P::SCROLL_SNAP_STOP
                | P::SCROLL_SNAP_ALIGN
                | P::ASPECT_RATIO
                | P::LINE_CLAMP
                | P::OVERFLOW_WRAP
                | P::HYPHENS
                | P::TEXT_WRAP_STYLE
                | P::WRITING_MODE
                | P::CONTENT_TRANSITION
                | P::TEXT_BOX_TRIM
                | P::TEXT_BOX_EDGE
        )
        || cfg!(exact_theme_modes) && p == P::MODE
}

/// Lightweight scalar-only runtime binding for product links with open style expressions
/// (e.g. compiled-once components taking numeric `width`, `height`, or `border-radius` props)
/// without linking the full CSS parser into `exact_core_product`.
#[inline(never)]
pub fn bind_scalar_style(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<Mounted<'_>>,
) -> Option<Binding> {
    if let Some(table) = alternatives::<GUARD_CALLS>(p, b, parse) {
        return Some(Box::new(table));
    }
    dynamic_style(p, b, parse, crate::rule_of(b, None)?.style()?, None)
}

fn dynamic_style(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    property: P,
    tracked: Option<(u16, bool)>,
) -> Option<Binding> {
    let is_open = crate::code::style_values::<GUARD_CALLS, false>(p, b, |_| Some(())).is_none();
    (is_open && property != P::LINE_HEIGHT && open_style_supported(property)).then(|| {
        Box::new(DynamicStyle {
            binding: *b,
            parse,
            open_height: None,
            tracked,
        }) as Binding
    })
}

/// A branch may skip the last instruction. A short literal suffix may
/// complete a unit begun in the variable part of a concatenation.
/// An empty unit matches every text suffix. Only numeric results rule it out.
pub fn may_return_unit(plan: &Plan, binding: &BindingsRow, unit: &str) -> bool {
    use exact_plan::{Opcode::*, SlotsId, Stdlib, StrId, TypeKind};
    let code = plan.code_at(binding.expr);
    let mut reader = exact_plan::bytes::Reader::new(&code);
    let mut possible = true;
    let mut fixed_suffix = false;
    // A sizing keyword must end in -content. A unit can also occur inside a function.
    let check_arms = matches!(unit, "" | "-content");
    while !reader.is_empty() {
        let Ok((op, args)) = exact_core_eval::instruction(&mut reader) else {
            return true;
        };
        let arg = args[0] as u32;
        possible = match op {
            Return => return possible,
            // Rule out the suffix both where an arm skips the next arm and at return.
            JumpIfFalse if check_arms => true,
            Jump if check_arms && !possible => true,
            Jump | JumpIfFalse | JumpIfNone | Map | Filter => return true,
            Number | Add | Sub | Mul | Div | Rem | Neg | LoadIndex => false,
            LoadSlot => plan.type_(plan.slot(SlotsId(arg)).ty).kind != TypeKind::Number,
            LoadDerive => plan.type_(plan.derives[arg as usize].ty).kind != TypeKind::Number,
            Call => !matches!(
                Stdlib::from_wire(arg as u8),
                Option::Some(
                    Stdlib::Floor | Stdlib::Ceil | Stdlib::Round | Stdlib::Min | Stdlib::Max
                )
            ),
            Concat => !fixed_suffix,
            DropLocal => possible,
            _ => true,
        };
        fixed_suffix = op == Str && {
            let suffix = plan.str(StrId(arg)).trim_end();
            strip_unit(suffix, unit).is_none()
                && strip_unit(unit, suffix).is_none()
                && !plan.theme.iter().any(|row| {
                    row.kind == 1
                        && plan.str(row.name).ends_with(suffix.trim_start())
                        && strip_unit(plan.str(row.value).trim(), unit).is_some()
                })
        };
        possible &= !(check_arms && fixed_suffix);
    }
    true
}

pub(crate) use exact_num::css_f64 as parse_css_number_open;

pub(crate) fn strip_unit<'a>(token: &'a str, expected: &str) -> Option<&'a str> {
    let (number, unit) = token.split_at_checked(token.len().checked_sub(expected.len())?)?;
    unit.eq_ignore_ascii_case(expected).then_some(number)
}

/// The numbers of a computed `stroke-dasharray`, as many dashes as gaps, one space apart.
/// `None` is a solid stroke: `none`, lengths that add up to 0, and a list that CSS refuses.
#[cfg(any(not(exact_core_product), exact_vectors))]
fn dashes(css: &str) -> Option<crate::paint::Dashes> {
    // As many as the compiler takes in a literal.
    const MAX: usize = 64;
    let (mut list, mut count, mut period) = (String::new(), 0, 0f32);
    for group in css.split(',') {
        let mut words = group.split_ascii_whitespace().peekable();
        // A comma stands between two numbers.
        words.peek()?;
        for word in words {
            let number = strip_unit(word, "px").unwrap_or(word);
            period += exact_num::css_f32(number).filter(|n| *n >= 0.)?;
            list.extend([if count == 0 { "" } else { " " }, number]);
            count += 1;
        }
    }
    if period <= 0. || !period.is_finite() || count > MAX {
        return None;
    }
    if count % 2 == 1 {
        list = format!("{list} {list}");
    }
    Some(list.into())
}

/// A direct binding can name a scalar that row mounting resolves through the theme.
pub fn themed_line_height(p: &Plan, _: &BindingsRow, value: &Value) -> Option<Declaration> {
    let resolved = crate::theme::line_height(p, value);
    open_line_height(resolved.as_ref().unwrap_or(value))
}

/// Read live lengths and percentages, numeric factors, normal and inherited clears.
/// The caller tries exact linked declarations before using this reader.
pub fn open_line_height(value: &Value) -> Option<Declaration> {
    use Declaration::{Clear, Set};
    let times = |n: f64, kind: fn(u32) -> StyleValue| {
        let value = n as f32;
        (n >= 0. && value.is_finite()).then_some(Set(kind(value.to_bits())))
    };
    // The compiler reads `em` at the initial font size of 16 px, and that length must be finite.
    let em = |n: f64| times(n, StyleValue::Em).filter(|_| (n as f32 * 16.).is_finite());
    if let Value::Number(n) = value {
        return times(*n, StyleValue::Factor);
    }
    let word = value.as_str()?;
    // The kernel trims Unicode whitespace for keywords and pixels, CSS whitespace for rem.
    let s = word.trim();
    if css_wide(s, &[]) {
        return Some(Clear);
    }
    #[cfg(exact_font_leading)]
    if let Some(i) = exact_schema::metrics::font_leading(s) {
        return Some(Set(StyleValue::Keyword(u16::from(i))));
    }
    if s.eq_ignore_ascii_case("normal") {
        return Some(Set(StyleValue::Auto));
    }
    let css = legacy::trim(word);
    if let Some((name, room)) = css.split_once('(') {
        let px = parse_pixel_length_open(legacy::trim(room.strip_suffix(')')?))?;
        let gap = name.eq_ignore_ascii_case("-exact-gap");
        return literal::line_gap(px).filter(|_| gap).map(Set);
    }
    if let Some(number) = strip_unit(css, "rem") {
        return literal::rem_line_height(number).map(Set);
    }
    if let Some(number) = strip_unit(css, "em") {
        return em(parse_css_number_open(number)?);
    }
    if let Some(number) = css.strip_suffix('%') {
        return em(parse_css_number_open(number)? / 100.);
    }
    let px = parse_css_number_open(strip_unit(s, "px")?)? as f32;
    literal::pixel_line_height(px).map(Set)
}

pub(crate) fn parse_pixel_length_open(token: &str) -> Option<f32> {
    let px = strip_unit(token, "px");
    let number = px.unwrap_or(token);
    if px.is_some() && number.len() <= 7 {
        let digits = number.strip_prefix('-').unwrap_or(number).as_bytes();
        if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) {
            let magnitude = digits
                .iter()
                .fold(0u32, |n, b| n * 10 + u32::from(b - b'0'));
            let n = magnitude as f32;
            return Some(if number.starts_with('-') { -n } else { n });
        }
    }
    let value = parse_css_number_open(number)?;
    let mantissa = number.split(['e', 'E']).next()?;
    if value.abs() > f32::MAX as f64
        || (px.is_none() && mantissa.bytes().any(|b| b.is_ascii_digit() && b != b'0'))
    {
        return None;
    }
    Some(value as f32)
}

pub(crate) fn parse_translate_parts_open(text: &str) -> Option<([f32; 2], [f32; 2], f32)> {
    let mut parts = legacy::words(text);
    let axis = |token: &str| match token.strip_suffix('%') {
        Some(n) => {
            let v = parse_css_number_open(n)?;
            (v.abs() <= f32::MAX as f64).then_some((0.0, v as f32))
        }
        None => parse_pixel_length_open(token).map(|l| (l, 0.0)),
    };
    let (x, px) = axis(parts.next()?)?;
    let (y, py) = parts.next().map_or(Some((0.0, 0.0)), axis)?;
    let z = parts.next().map_or(Some(0.0), parse_pixel_length_open)?;
    parts.next().is_none().then_some(([x, y], [px, py], z))
}

/// Read one px term between the exact delimiters linked for this declaration.
pub fn math_px(value: &Value, prefix: &str, suffix: &str) -> Option<[u8; 8]> {
    let word = value.as_str()?.strip_prefix(prefix)?.strip_suffix(suffix)?;
    let px = parse_css_number_open(word)?;
    // Both spellings of zero must compare equal in the retained style.
    Some((px + 0.).to_le_bytes())
}

/// Read two live numbers of one sum as one amount. `terms` has the sum in source order: a written
/// value (`false`) or the sign of the next live number (`true`).
pub fn math_px_sum(
    value: &Value,
    prefix: &str,
    between: &str,
    suffix: &str,
    terms: &[(f64, bool)],
) -> Option<[u8; 8]> {
    let words = value.as_str()?.strip_prefix(prefix)?.strip_suffix(suffix)?;
    let (first, second) = words.split_once(between)?;
    let mut numbers = [first, second].into_iter().map(parse_css_number_open);
    let mut px = 0.;
    for &(term, live) in terms {
        px += if live { term * numbers.next()?? } else { term };
    }
    // An infinite sum stays so: the calculation around it can still bring it into range.
    Some((px + 0.).to_le_bytes())
}

// Keep the kernel and the wide-colour machinery out of generated products.
#[path = "../../../color/src/legacy.rs"]
mod legacy;
use crate::vocab::f64_round as round;

pub(crate) fn srgb(s: &str) -> Option<u32> {
    let s = s.trim();
    let c = if s.contains('(') {
        let lower = s.to_ascii_lowercase();
        let (name, body) = lower.strip_suffix(')')?.split_once('(')?;
        legacy::function(name, body)?.0
    } else {
        legacy::simple(s)?
    };
    let alpha = legacy::channel(c.a * 255.);
    Some(u32::from_be_bytes([c.r, c.g, c.b, alpha]))
}

fn open_colour(s: &str) -> Option<StyleValue> {
    let Some(pair) = s.strip_prefix("light-dark(") else {
        return srgb(s).map(StyleValue::Color);
    };
    let mut halves = split_top(pair.strip_suffix(')')?, |c| c == ',');
    let colours = [srgb(halves.next()?)?, srgb(halves.next()?)?];
    let pair = StyleValue::ColorPair(colours);
    halves.next().is_none().then_some(pair)
}

/// A CSS colour in sRGB, or a `light-dark()` pair of them, as its light and dark values.
pub fn colour_text(text: &str) -> Option<[u32; 2]> {
    colour_pair(open_colour(text.trim())?)
}

/// Read an open style or paint binding with all supported scalar forms.
pub fn parse_scalar_open(p: &Plan, b: &BindingsRow, value: &Value) -> Option<Declaration> {
    parse_scalar_open_with_numbers::<true>(p, b, value)
}

/// An open binding can receive a token name that has no generated guard.
pub fn parse_scalar_open_with_numbers<const SRGB: bool>(
    p: &Plan,
    b: &BindingsRow,
    value: &Value,
) -> Option<Declaration> {
    let number = value
        .as_str()
        .filter(|_| crate::theme::takes_number(b.id))
        .and_then(|s| crate::theme::fixed_number(p, s))
        .map(Value::Number);
    parse_scalar_open_with::<SRGB>(p, b, number.as_ref().unwrap_or(value))
}

/// Generated products link the sRGB reader only for an open colour binding.
pub fn parse_scalar_open_with<const SRGB: bool>(
    p: &Plan,
    b: &BindingsRow,
    value: &Value,
) -> Option<Declaration> {
    parse_scalar(p, b, value, SRGB.then_some(open_colour))
}

pub(crate) fn literal_colour(p: &Plan, raw: &str) -> Option<StyleValue> {
    let resolved = crate::theme::colour(p, raw).unwrap_or(raw);
    literal::value_in(P::COLOR, literal::Literal::Str(resolved), None)
}

fn colour_pair(colour: StyleValue) -> Option<[u32; 2]> {
    match colour {
        StyleValue::Color(c) => Some([c, c]),
        StyleValue::ColorPair(pair) => Some(pair),
        _ => None,
    }
}

/// An empty value or a CSS-wide keyword that resets the property, or one of `also`.
fn css_wide(raw: &str, also: &[&str]) -> bool {
    raw.is_empty()
        || ["unset", "inherit"]
            .iter()
            .chain(also)
            .any(|kw| raw.eq_ignore_ascii_case(kw))
}

/// An authored reset inherits the face. A family supplied by lowering uses its literal keyword.
pub fn family_keyword(b: &BindingsRow, raw: &str) -> Option<StyleValue> {
    if b.written {
        return css_wide(raw.trim(), &[]).then_some(StyleValue::Auto);
    }
    literal::value_in(P::FONT_FAMILY, literal::Literal::Str(raw), None)
}

/// Leave functions such as `light-dark(…)` intact when splitting shadow layers and tokens.
pub(crate) fn split_top<'a>(
    raw: &'a str,
    sep: impl Fn(char) -> bool + 'a,
) -> impl Iterator<Item = &'a str> {
    let mut depth = 0usize;
    raw.split(move |c| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => return depth == 0 && sep(c),
        }
        false
    })
}

/// A glyph shadow can use the current ink and has neither spread nor an inset.
fn parse_shadows_open(
    raw: &str,
    text: bool,
    read: impl Fn(&str) -> Option<StyleValue>,
) -> Option<Declaration> {
    use crate::paint::{ShadowColour, ShadowLayer, ShadowList};
    if css_wide(raw, &["none"]) {
        return Some(Declaration::EmptyShadow);
    }
    let mut layers = Vec::new();
    for part in split_top(raw, |c| c == ',') {
        let (mut inset, mut lengths, mut n, mut colour) = (false, [0f32; 4], 0, None);
        let mut closed = false;
        for token in split_top(part, |c| c.is_ascii_whitespace()).filter(|s| !s.is_empty()) {
            if let Some(px) = parse_pixel_length_open(token) {
                if closed {
                    return None;
                }
                *lengths.get_mut(n)? = px;
                n += 1;
                continue;
            }
            closed = n != 0;
            if !text && token.eq_ignore_ascii_case("inset") && !inset {
                inset = true;
            } else if text && colour.is_none() && token.eq_ignore_ascii_case("currentcolor") {
                colour = Some(ShadowColour::Current);
            } else if colour.is_none() {
                colour = Some(match read(token)? {
                    StyleValue::Color(c) => ShadowColour::Fixed(c),
                    StyleValue::ColorPair(p) => ShadowColour::Pair(p),
                    _ => return None,
                });
            } else {
                return None;
            }
        }
        if n < 2 || lengths[2] < 0. || layers.len() == 8 {
            return None;
        }
        if text {
            if n > 3 || !layers.is_empty() {
                return None;
            }
            lengths[2] *= 0.5;
            colour.get_or_insert(ShadowColour::Current);
        }
        layers.push(ShadowLayer {
            colour: colour?,
            geometry: lengths.map(f32::to_bits),
            inset,
            drop: text,
        });
    }
    let build = if text {
        ShadowList::text
    } else {
        ShadowList::new
    };
    Some(Declaration::Shadows(build(layers.into_boxed_slice())))
}

fn parse_scalar(
    p: &Plan,
    b: &BindingsRow,
    value: &Value,
    parse_colour: Option<fn(&str) -> Option<StyleValue>>,
) -> Option<Declaration> {
    use crate::paint::{PaintField as F, PaintOp, ScopeColor, Tint, VectorColor};
    use crate::vocab::StyleId;
    use Declaration::{Clear, Paint, Set};

    let text = || value.as_str().map(str::trim);
    let css = || value.as_str().map(legacy::trim);
    let srgb = |s: &str| parse_colour?(crate::theme::colour(p, s).unwrap_or(s));
    let pair = |s: &str| colour_pair(literal_colour(p, s)?);
    // A choice the generator took for closed can reach a reader linked without sRGB.
    let shade = |s: &str| srgb(s).or_else(|| literal_colour(p, s));
    if let Some(id) = StyleId::from_bit(u32::from(b.id)) {
        if id == StyleId::PlaceholderColor {
            let raw = text()?;
            return Some(if css_wide(raw, &[]) {
                Clear
            } else {
                Declaration::PlaceholderColour(pair(raw)?)
            });
        }
        if let Some(field) = crate::paint::field(id.name()) {
            let number = |s: Option<&str>| {
                let n = match value {
                    Value::Number(n) => *n as f32,
                    _ => s?.parse::<f32>().ok()?,
                };
                n.is_finite().then_some(n)
            };
            let opacity = || Some(number(text())?.clamp(0., 1.).to_bits());
            let paint = |op| Some(Paint(op));
            match field {
                #[cfg(any(not(exact_core_product), exact_vectors))]
                F::VectorMetric(i) => {
                    let n = number(text().map(|s| s.strip_suffix("px").unwrap_or(s)))?;
                    let n = match i {
                        0 | 1 => n.max(0.),
                        2 => n.clamp(0., 1.),
                        _ => n,
                    };
                    return paint(PaintOp::vector_metric(i, n.to_bits()));
                }
                #[cfg(any(not(exact_core_product), exact_vectors))]
                F::StrokeDasharray => {
                    let list = match value {
                        Value::Number(n) => dashes(&format!("{}", exact_num::Shortest(*n))),
                        _ => dashes(value.as_str()?),
                    };
                    return Some(list.map_or(Clear, Declaration::Dashes));
                }
                F::ZIndex => {
                    let index = match value {
                        Value::Number(n) if f64::from(*n as i32) == *n => Some(*n as i32),
                        _ if text()?.eq_ignore_ascii_case("auto") => None,
                        _ => Some(text()?.parse().ok()?),
                    };
                    return paint(PaintOp::z_index(index));
                }
                F::Corner(i) => {
                    if let Some(rem) = css().and_then(|s| strip_unit(s, "rem")) {
                        return PaintOp::rem(i, parse_css_number_open(rem)? as f32).map(Paint);
                    }
                    let n = number(text().and_then(|s| s.strip_suffix("px")))?;
                    return (n >= 0.).then(|| Paint(PaintOp::points(i, n.to_bits())));
                }
                F::Opacity => return paint(PaintOp::opacity(opacity()?)),
                F::PressOpacity => return paint(PaintOp::press_opacity(opacity()?)),
                F::PressOpacityTo => return paint(PaintOp::press_opacity_to(opacity()?)),
                F::Scale => {
                    let pair = match value {
                        Value::Number(_) => [number(None)?; 2],
                        _ => exact_schema::scale::parse(text()?)?,
                    };
                    return paint(PaintOp::scale(pair.map(f32::to_bits)));
                }
                F::PressScale => return paint(PaintOp::press_scale(number(text())?.to_bits())),
                F::Translate | F::TranslatePercent | F::TranslateZ => {
                    let raw = css()?;
                    if raw.eq_ignore_ascii_case("none") {
                        return Some(Clear);
                    }
                    let (px, pct, z) = parse_translate_parts_open(raw)?;
                    return paint(match field {
                        F::Translate => PaintOp::translate(px.map(f32::to_bits)),
                        F::TranslatePercent => PaintOp::translate_percent(pct.map(f32::to_bits)),
                        _ => PaintOp::translate_z(z.to_bits()),
                    });
                }
                F::Shadows => {
                    return parse_shadows_open(text()?, b.is_style(StyleId::TextShadow), shade)
                }
                F::ColorScheme => {
                    let raw = text()?;
                    if css_wide(raw, &["normal"]) {
                        return Some(Clear);
                    }
                    let scheme = exact_schema::ColorScheme::ALL
                        .into_iter()
                        .find(|s| raw.eq_ignore_ascii_case(s.name()))?;
                    return paint(PaintOp::color_scheme(scheme as u32));
                }
                #[cfg(any(not(exact_core_product), exact_host_appkit, feature = "windows-cursor"))]
                F::Cursor => {
                    let raw = text()?;
                    if css_wide(raw, &["initial"]) {
                        return Some(Clear);
                    }
                    let cursor = exact_schema::Cursor::ALL
                        .into_iter()
                        .find(|c| raw.eq_ignore_ascii_case(c.name()))?;
                    return paint(PaintOp::cursor(cursor as u32));
                }
                F::ScrollEdgeEffect | F::ScrollEdgeHidden => {
                    let raw = text()?;
                    if raw.is_empty() || raw.eq_ignore_ascii_case("unset") {
                        return Some(Clear);
                    }
                    return paint(if field == F::ScrollEdgeHidden {
                        PaintOp::scroll_edge_hidden(exact_schema::SafeAreaEdges::bits(raw)?.into())
                    } else {
                        PaintOp::scroll_edge_effect(
                            crate::vocab::ScrollEdgeEffect::parse_style(raw)?.into(),
                        )
                    });
                }
                F::Background
                | F::PressBackgroundColor
                | F::Border(_)
                | F::AccentColor
                | F::GlassTint
                | F::Tint
                | F::CaretColor
                | F::Fill
                | F::Stroke => {
                    let raw = text()?;
                    if css_wide(raw, &[]) {
                        #[cfg(any(target_os = "ios", exact_no_scene_colours))]
                        if let F::Border(i) = field {
                            return paint(PaintOp::border(i, [0, 0]));
                        }
                        return Some(Clear);
                    }
                    let current = raw.eq_ignore_ascii_case("currentcolor");
                    let rgb = || colour_pair(srgb(raw)?);
                    let vector = || match raw {
                        _ if current => Some(VectorColor::Current),
                        s if s.eq_ignore_ascii_case("none") => Some(VectorColor::None),
                        // An open background must not change which SVG colours AppKit accepts.
                        #[cfg(any(
                            not(exact_core_product),
                            all(exact_android_canvas, exact_vectors)
                        ))]
                        _ if parse_colour.is_some() => rgb().map(VectorColor::Pair),
                        _ => pair(raw).map(VectorColor::Pair),
                    };
                    let auto = raw.eq_ignore_ascii_case("auto");
                    return paint(match field {
                        F::Background => PaintOp::background(rgb()?),
                        F::PressBackgroundColor => PaintOp::press_background_color(rgb()?),
                        F::Border(i) => PaintOp::border(i, rgb()?),
                        F::AccentColor if auto => PaintOp::accent_color(ScopeColor::Auto),
                        F::AccentColor => PaintOp::accent_color(ScopeColor::Pair(pair(raw)?)),
                        F::GlassTint => PaintOp::glass_tint(rgb().or_else(|| pair(raw))?),
                        F::Tint if current => PaintOp::tint(Tint::Current),
                        F::Tint => PaintOp::tint(Tint::Pair(pair(raw)?)),
                        F::CaretColor if auto => PaintOp::caret_color(None),
                        F::CaretColor => PaintOp::caret_color(Some(rgb()?)),
                        F::Fill => PaintOp::fill(vector()?),
                        F::Stroke => PaintOp::stroke(vector()?),
                        _ => unreachable!(),
                    });
                }
                _ => {}
            }
        }
    }
    let property = crate::rule_of(b, None)?.style()?;
    // The selected line-height reader distinguishes numeric factors from unitless text.
    if property == P::LINE_HEIGHT || !open_style_supported(property) {
        return None;
    }
    let percentage = css()
        .and_then(|s| s.strip_suffix('%'))
        .filter(|_| crate::binding_closed_values(p, b, |_| Some(())).is_none());
    if let Some(number) = percentage {
        let id = StyleId::from_bit(u32::from(b.id))?;
        if id.codec() != exact_schema::StyleCodec::Dimension || id.refuses_percent() {
            return None;
        }
        let percent = parse_css_number_open(number)?;
        let signed =
            property.margin_side().is_some() || property.offset() || property.underline_offset();
        if percent < 0. && !signed {
            return None;
        }
        let points = crate::vocab::f64_round(percent * 100.);
        return (f64::from(i32::MIN)..=f64::from(i32::MAX))
            .contains(&points)
            .then_some(Set(StyleValue::Percent(points as i32)));
    }
    if matches!(property, P::COLOR | P::TEXT_DECORATION_COLOR) {
        let raw = text()?;
        return Some(if css_wide(raw, &["currentcolor"]) {
            Clear
        } else if property == P::COLOR {
            Set(srgb(raw)?)
        } else {
            Set(StyleValue::ColorPair(colour_pair(srgb(raw)?)?))
        });
    }
    if property == P::FONT_FAMILY {
        let index = if let Some(n) = value.as_number() {
            (n >= 0. && n < p.stacks.len() as f64 && crate::vocab::f64_fract_is_zero(n))
                .then_some(n as u16)
        } else {
            let raw = value.as_str()?;
            if let Some(face) = family_keyword(b, raw) {
                return Some(Set(face));
            }
            if css_wide(raw.trim(), &["initial", "revert", "revert-layer"]) {
                return Some(Clear);
            }
            crate::theme::family(p, raw).or_else(|| crate::theme::font_family_stack(p, raw))
        };
        if let Some(i) = index {
            return Some(Set(StyleValue::Keyword(i)));
        }
    }
    crate::baked::scalar(property, value, None).map(Set)
}

/// A changed border, gesture-target height or SVG dimension can leave the frame unchanged. Its
/// selected scalar also belongs to the immutable host row used to decide whether to
/// publish side rows. Admission binds every width and height of the plan without a node, and
/// must not search the plan for each.
pub fn bind_painted_style(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    at: Option<Mounted<'_>>,
) -> Option<Binding> {
    let property = crate::rule_of(b, None)?.style()?;
    let dimension = at.is_some_and(|at| crate::native_tables::tracks_dimension(p, b, at));
    let tracked = (property.paints_edge() || dimension).then_some((b.id, dimension));
    if let Some(table) =
        alternatives::<{ GUARD_CALLS | DISPLAY_TOGGLE | OPTIONAL_DISPLAY }>(p, b, parse)
    {
        return Some(match tracked {
            Some((id, height)) => Box::new(BorderBinding(id, height, table)),
            None => Box::new(table),
        });
    }
    dynamic_style(p, b, parse, property, tracked)
}

fn choice_scalar(d: &Declaration, height: bool) -> Result<u32, CoreFault> {
    if height {
        return Ok(match d {
            Declaration::Set(StyleValue::Length(raw)) => *raw as u32,
            Declaration::Set(StyleValue::Points(bits)) => *bits,
            _ => u32::MAX,
        });
    }
    match d {
        Declaration::Set(v) => v.edge_scalar().ok_or(CoreFault::InvalidPlan),
        Declaration::Clear | Declaration::Invalid(_) => Ok(u32::MAX),
        _ => Err(CoreFault::InvalidPlan),
    }
}

struct DynamicStyle<F> {
    binding: BindingsRow,
    parse: F,
    open_height: Option<StyleLink>,
    tracked: Option<(u16, bool)>,
}

impl<F: Fn(&Plan, &BindingsRow, &Value) -> Option<Declaration>> BoundStyle for DynamicStyle<F> {
    fn publish(&self, value: &Value, mut write: StyleWrite<'_, '_>) -> Result<(), CoreFault> {
        let d = if matches!(value, Value::Option(None)) {
            Declaration::Clear
        } else {
            (self.parse)(write.plan, &self.binding, value)
                .or_else(|| {
                    let read = self.open_height?;
                    read(write.plan, &self.binding, value).or_else(|| {
                        let word = literal::Literal::Str(value.as_str()?);
                        write
                            .turn
                            .baked_style(None, P::LINE_HEIGHT, self.binding.written, word)
                            .map(Declaration::Set)
                    })
                })
                .ok_or(CoreFault::MalformedStyle)?
        };
        // A host links the room between lines for a plan that names it. A word that the plan
        // cannot foresee, such as one from a server, gives none.
        let unforeseen = matches!(d, Declaration::Set(StyleValue::Length(..=-1)))
            && !crate::gaps_lines(write.plan)(self.binding);
        #[cfg(exact_font_leading)]
        let unforeseen = unforeseen
            || matches!(d, Declaration::Set(StyleValue::Keyword(_)))
                && self.open_height.is_some()
                && !crate::requests_leading(write.plan)(self.binding);
        if self.open_height.is_some()
            && (unforeseen || matches!(d, Declaration::Invalid(_) | Declaration::MalformedHeight))
        {
            return Err(CoreFault::MalformedStyle);
        }
        if let Some((id, height)) = self.tracked {
            let scalar = choice_scalar(&d, height)?;
            d.publish(&mut write)?;
            return write.turn.set_style_choice(write.site, id, scalar);
        }
        d.publish(&mut write)
    }
}

/// The product selected a bound physical edge by its schema ordinal.
#[inline(never)]
pub fn bind_border(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<Mounted<'_>>,
) -> Option<Binding> {
    Some(Box::new(BorderBinding(
        b.id,
        false,
        alternatives::<0>(p, b, parse)?,
    )))
}

#[inline(never)]
pub fn bind_guarded_border(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<Mounted<'_>>,
) -> Option<Binding> {
    Some(Box::new(BorderBinding(
        b.id,
        false,
        alternatives::<GUARD_CALLS>(p, b, parse)?,
    )))
}

struct BorderBinding(u16, bool, Alternatives);

impl Alternatives {
    fn get(&self, value: &Value) -> Result<&Declaration, CoreFault> {
        match value {
            Value::Option(None) => self.none.as_ref(),
            Value::Number(n) => self.numbers.get(&n.to_bits()),
            v => v.as_str().and_then(|s| self.strings.get(s)),
        }
        .ok_or(CoreFault::MalformedStyle)
    }
}

impl BoundStyle for BorderBinding {
    fn publish(&self, value: &Value, mut write: StyleWrite<'_, '_>) -> Result<(), CoreFault> {
        let d = self.2.get(value)?;
        let scalar = choice_scalar(d, self.1)?;
        d.publish(&mut write)?;
        write.turn.set_style_choice(write.site, self.0, scalar)
    }
}

impl BoundStyle for Alternatives {
    fn publish(&self, value: &Value, mut write: StyleWrite<'_, '_>) -> Result<(), CoreFault> {
        self.get(value)?.publish(&mut write)
    }
}

impl Declaration {
    pub fn invalid_value(property: &str, value: &Value) -> Self {
        let mut shown = String::new();
        exact_plan::value::untyped_json(value, &mut shown);
        Self::Invalid(format!("invalid {property} value {shown}; unset"))
    }

    /// A product links this fallback only for properties that require a nonnegative length.
    /// A missing reader for another unit or calculation must still refuse the turn.
    pub fn negative_length(property: &str, value: &Value) -> Option<Self> {
        let n = match value {
            Value::Number(n) => *n,
            _ => {
                let raw = legacy::trim(value.as_str()?);
                let number = strip_unit(raw, "rem").or_else(|| strip_unit(raw, "px"))?;
                parse_css_number_open(number)?
            }
        };
        (n.is_finite() && n < 0.).then(|| Self::invalid_value(property, value))
    }

    /// The declaration as each mode has it. What a host can draw or must link depends on all
    /// of them, so a check reads a declaration through this.
    #[inline]
    pub fn in_modes(&self) -> &[Declaration] {
        #[cfg(exact_theme_modes)]
        if let Self::Moded(moded) = self {
            return &moded.values;
        }
        core::slice::from_ref(self)
    }

    /// Box values an open binding can parse. Precomputed choices exclude
    /// letter spacing and add display and horizontal overflow.
    pub fn supports_box_value(p: P) -> bool {
        p.font_relative_length()
            || p.border_style_side().is_some()
            || p.border_width_side().is_some()
            || matches!(
                p,
                P::SHRINK
                    | P::FLEX_GROW
                    | P::BOX_SIZING
                    | P::APPEARANCE
                    | P::FLEX_DIRECTION
                    | P::WRAP
                    | P::ALIGN
                    | P::ALIGN_SELF
                    | P::JUSTIFY_ITEMS
                    | P::ALIGN_CONTENT
                    | P::JUSTIFY
                    | P::POSITION
                    | P::WHITE_SPACE
                    | P::TEXT_OVERFLOW
                    | P::TEXT_DECORATION
                    | P::TEXT_TRANSFORM
                    | P::OPACITY
                    | P::ORDER
            )
    }

    fn publish(&self, write: &mut StyleWrite<'_, '_>) -> Result<(), CoreFault> {
        let Field::Style(property, written) = write.field else {
            return Err(CoreFault::InvalidPlan);
        };
        let operand = match self {
            Declaration::Set(v) => Some(StyleOperand::binding(*v, written)),
            Declaration::Clear => None,
            Declaration::Invalid(detail) => {
                write.journal.push(format!("view {}: {detail}", write.view));
                None
            }
            _ => return Err(CoreFault::InvalidPlan),
        };
        write.turn.set_style_value(write.site, property, operand)
    }
}

impl Alternatives {
    fn insert(&mut self, v: Value, d: Declaration) -> Option<()> {
        match v {
            Value::Option(None) => self.none.replace(d),
            Value::Number(n) => self.numbers.insert(n.to_bits(), d),
            s => self.strings.insert(s.as_str()?.to_owned(), d),
        };
        Some(())
    }
}

pub(crate) fn alternatives<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    parse: impl Fn(&Plan, &BindingsRow, &Value) -> Option<Declaration>,
) -> Option<Alternatives> {
    let mut out = Alternatives::default();
    guarded_values::<SELECT>(p, b, |v: Value| {
        let d = parse(p, b, &v)?;
        // Direct line heights retain their view number. The region check
        // separately refuses invalid alternatives in a row.
        if matches!(d, Declaration::Invalid(_))
            && !p.regions.is_empty()
            && !b.is_style(crate::vocab::StyleId::LineHeight)
        {
            return None;
        }
        out.insert(v, d)
    })?;
    Some(out)
}

/// Whether a closed alternative of a computed style binding is a named text style: what
/// the generated links ask of each binding, and no product does.
pub(crate) fn names_style(p: &Plan, b: &BindingsRow, parse: StyleLink) -> bool {
    alternatives::<GUARD_CALLS>(p, b, parse).is_some_and(|a| {
        let mut all = a.numbers.values().chain(a.strings.values());
        all.any(|d| matches!(d, Declaration::Set(v) if v.is_text_style()))
    })
}

/// Each closed alternative of a computed style binding and its parsed declaration, in
/// the order the generated link lists them; `None` when the domain is open.
pub fn forms(p: &Plan, b: &BindingsRow, parse: StyleLink) -> Option<Vec<(Value, Declaration)>> {
    guarded_forms::<0>(p, b, parse)
}

/// [`forms`] with the selected guard calls and display option matches.
pub fn guarded_forms<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    parse: impl Fn(&Plan, &BindingsRow, &Value) -> Option<Declaration>,
) -> Option<Vec<(Value, Declaration)>> {
    let a = alternatives::<SELECT>(p, b, parse)?;
    let numbers = a
        .numbers
        .into_iter()
        .map(|(n, d)| (Value::Number(f64::from_bits(n)), d));
    Some(
        numbers
            .chain(a.strings.into_iter().map(|(s, d)| (Value::str(&s), d)))
            .chain(a.none.map(|d| (Value::Option(None), d)))
            .collect(),
    )
}

/// The display keywords the plan's display bindings name: a literal's, and each closed
/// alternative of a computed one. `None` where a binding's domain is open, so that any
/// keyword may arrive and a product links every solver. A measured leaf's display names
/// no solver: a text, field or native button is laid out as a leaf whatever it says.
pub fn display_forms(p: &Plan) -> Option<BTreeSet<String>> {
    let mut forms = BTreeSet::new();
    each_display::<{ GUARD_CALLS | DISPLAY_TOGGLE | OPTIONAL_DISPLAY }>(p, |word| {
        forms.insert(word.to_owned());
    })?;
    Some(forms)
}

/// Flex and grid roots used by a generated layout driver and required at admission.
pub fn solvers<const SELECT: u32>(p: &Plan) -> (bool, bool) {
    let (flex, grid) = declared_solvers::<SELECT>(p);
    (flex || crate::lists::uses_window(p), grid)
}

pub(super) fn has_table(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|n| crate::sites::table_part(p, &n).is_some())
}

pub(super) fn declared_solvers<const SELECT: u32>(p: &Plan) -> (bool, bool) {
    let (mut flex, mut grid) = (false, false);
    let known = each_display::<SELECT>(p, |word| match word {
        "grid" => grid = true,
        _ => flex |= flexes(word),
    });
    grid |= has_table(p);
    if known.is_some() {
        (flex, grid)
    } else {
        (true, true)
    }
}

/// Whether a flex container of the plan may be a column, which the flex solver lays out
/// again from the layout it kept: a box whose own display may be flex declares a direction
/// that is not a row in every value it may take, or a list's window makes columns of its
/// rows. No direction is a row.
pub fn flex_columns(p: &Plan) -> bool {
    let row = |v: &Value| matches!(v.as_str(), Some("row" | "row-reverse"));
    let direction = crate::vocab::StyleId::FlexDirection as u16;
    let kind = BindingKind::Style;
    crate::lists::uses_window(p)
        || p.nodes.iter().any(|node| {
            let mut bindings = node_bindings(p, &node);
            let mut flex = false;
            bindings.any(|b| {
                b.kind == kind && b.id == direction && !crate::lists::every_value(p, &b, row)
            }) && (guarded_display(p, &node, &mut |word| flex |= flexes(word)).is_none() || flex)
        })
}

/// Whether a display keyword is laid out by the flex solver.
fn flexes(word: &str) -> bool {
    !matches!(word, "grid" | "block" | "none")
}

/// [`node_display`] as the product generator reads it, with every guard's calls.
fn guarded_display(p: &Plan, node: &NodesRow, word: &mut impl FnMut(&str)) -> Option<()> {
    node_display::<{ GUARD_CALLS | DISPLAY_TOGGLE | OPTIONAL_DISPLAY }>(p, node, word)
}

fn each_display<const SELECT: u32>(p: &Plan, mut word: impl FnMut(&str)) -> Option<()> {
    (p.nodes.iter()).try_for_each(|node| node_display::<SELECT>(p, &node, &mut word))
}

/// The display keywords one node may take, or `None` where its domain is open. A measured
/// leaf has none.
fn node_display<const SELECT: u32>(
    p: &Plan,
    node: &NodesRow,
    word: &mut impl FnMut(&str),
) -> Option<()> {
    let display = crate::vocab::StyleId::Display as u16;
    for b in node_bindings(p, node) {
        // The empty detail starts hidden. Opening the split reveals a flex column.
        if b.is_prop(crate::vocab::PropId::NavigationSplit)
            && b.direct_text(p) == Some("placeholder")
        {
            word("flex");
        }
        if b.kind != BindingKind::Style || b.id != display {
            continue;
        }
        if crate::sites::selected_layout_kind::<false, 0>(p, node).is_some_and(|kind| {
            kind.is_text()
                || kind.is_form_control()
                || matches!(
                    kind,
                    LayoutKind::Button
                        | LayoutKind::Progress
                        | LayoutKind::ProgressBar
                        | LayoutKind::Image
                        | LayoutKind::Svg
                        | LayoutKind::Video
                        | LayoutKind::NativeView
                )
        }) {
            continue;
        }
        match crate::direct(&p.code_at(b.expr), exact_plan::Opcode::Str) {
            Some(id) => {
                word(p.str(exact_plan::StrId(id)));
            }
            None => guarded_values::<SELECT>(p, &b, |v| {
                word(v.as_str()?);
                Some(())
            })?,
        }
    }
    Some(())
}

/// The typed literal a generated style link answers for, including numeric paint rows.
pub fn literal_value(p: &Plan, b: &BindingsRow) -> Option<Value> {
    scalar_value(p, b.expr)
}

pub(crate) fn scalar_value(p: &Plan, expr: exact_plan::Code) -> Option<Value> {
    Some(match crate::code::Scan::scalar(&p.code_at(expr))? {
        crate::code::Value::Number(n) => Value::Number(n),
        crate::code::Value::Bool(v) => Value::Bool(v),
        crate::code::Value::Str(s) => Value::str(p.str(s)),
    })
}
