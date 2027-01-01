//! Attribute values checked against what they set, at compile time: a
//! literal style value by the kernel's own row parser, a computed one and a
//! prop by type (LLP 1017 P1a).
use crate::style_names::press_refusal;
use crate::{edits, err, media, symbols, tags, vocab, FontUse, LowerError};
use contract_syntax::{Attr, Expr, Span, TemplatePart};
use contract_types::{Ref, Scope, Shapes, Ty};
use exact_kernel_style::style::sides as box_sides;
use exact_kernel_style::{PropId, StyleId, StyleValue, StyleValueError};
use std::collections::{HashMap, HashSet};
use std::{cell::Cell, rc::Rc};

mod prop_syntax;
mod prop_value;
mod style_syntax;
pub(crate) use prop_syntax::{prop_syntax, PropSyntax};
pub(crate) use prop_value::{
    aria_bool_literal, aria_takes_bool, aria_words, bool_words, check_prop_value,
};
use style_syntax::row_syntax;
pub(crate) use style_syntax::{
    additional, box_words, enum_argument, grid_tokens, run_time_words, safe_area_padding,
    style_binding, style_input, style_syntax, StyleSyntax,
};

/// A literal, as an author wrote it, for a message.
fn literal_text(e: &Expr) -> String {
    match e {
        Expr::Number(n, _) => format!("{n}"),
        Expr::Str(s, _) => format!("\"{s}\""),
        Expr::Bool(b, _) => format!("{b}"),
        _ => "…".into(),
    }
}
/// A string literal's text, or a template's whose every part is literal, as
/// a component's prop can leave one: what the attribute says, whatever the app does.
pub(crate) fn constant_text(e: &Expr) -> Option<String> {
    match e {
        Expr::Str(s, _) => Some(s.clone()),
        Expr::Template(parts, _) => parts
            .iter()
            .map(|part| match part {
                TemplatePart::Text(t) | TemplatePart::Expr(Expr::Str(t, _)) => Some(t.as_str()),
                TemplatePart::Expr(_) => None,
            })
            .collect(),
        _ => None,
    }
}
/// `navigationSplit`'s column width written as a number: its text, as the
/// prop carries it (LLP 1116.004 D1.2).
pub(crate) fn split_width(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Number(n, span) => Some(Expr::Str(n.to_string(), *span)),
        _ => None,
    }
}
/// `glassGroup`'s value to compile (LLP 1053.000.000 D1, 1053.000.000.000
/// D1): each literal spacing, at the top and in every arm of a choice, is 0 to
/// 10,000 points; `"auto"` is rewritten to the reserved `-1`; any other string
/// literal is refused.
pub(crate) fn glass_group(e: &Expr) -> Result<Expr, LowerError> {
    match e {
        Expr::Str(s, span) if s == "auto" => Ok(Expr::Number(-1.0, *span)),
        Expr::Str(s, span) => err(
            "lower-attr-value",
            format!("`glassGroup` takes a spacing in points or `\"auto\"`; given `\"{s}\"`"),
            *span,
        ),
        Expr::Ternary(c, a, b, span) => Ok(Expr::Ternary(
            c.clone(),
            Box::new(glass_group(a)?),
            Box::new(glass_group(b)?),
            *span,
        )),
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => Ok(Expr::Match {
            subject: subject.clone(),
            var: var.clone(),
            some: Box::new(glass_group(some)?),
            none: Box::new(glass_group(none)?),
            span: *span,
        }),
        // A shared derive's `let`: its value rewritten only when it is a
        // spacing as written (a condition it binds is not), its body always.
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Ok(Expr::Let {
            name: name.clone(),
            value: Box::new(if spacing_tree(value) {
                glass_group(value)?
            } else {
                (**value).clone()
            }),
            body: Box::new(glass_group(body)?),
            span: *span,
        }),
        _ => {
            if let Some(spacing) = numeric_literal(e) {
                if !(0.0..=10_000.0).contains(&spacing) {
                    return err(
                        "lower-attr-value",
                        format!("`glassGroup` takes a spacing from 0 to 10000 points, or `\"auto\"`; given {spacing}"),
                        e.span(),
                    );
                }
            }
            Ok(e.clone())
        }
    }
}
/// Whether a value is a spacing as written: `"auto"`, a number, or a choice
/// of them.
fn spacing_tree(e: &Expr) -> bool {
    match e {
        Expr::Str(s, _) => s == "auto",
        Expr::Ternary(_, a, b, _) => spacing_tree(a) && spacing_tree(b),
        Expr::Match { some, none, .. } => spacing_tree(some) && spacing_tree(none),
        Expr::Let { body, .. } => spacing_tree(body),
        _ => numeric_literal(e).is_some(),
    }
}
pub(crate) fn numeric_literal(e: &Expr) -> Option<f64> {
    e.numeric_literal()
}
/// Whether each number that is written lies from 0 to 1. A computed one is checked when it arrives.
fn share(e: &Expr) -> bool {
    match e {
        Expr::Ternary(_, yes, no, _) => share(yes) && share(no),
        _ => numeric_literal(e).is_none_or(|n| (0.0..=1.0).contains(&n)),
    }
}
fn whole_i64(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0 && n >= i64::MIN as f64 && n < -(i64::MIN as f64)
}
/// A CSS-text row's refusal with the kernel's own reason (LLP 1077).
fn named(e: &StyleValueError, v: &exact_kernel_style::StyleValue) -> Option<&'static str> {
    if let (StyleValueError::OutOfRange { style }, Some(_)) = (e, crate::cx::percentage(v)) {
        return Some(match style {
            // A percentage of the font size, which ends where an `em` does.
            StyleId::LineHeight => "this percentage is at most 209,715,187%",
            _ => "this percentage is at most 21,474,836.47%",
        });
    }
    let exact_kernel_style::StyleValue::Text(t) = v else {
        return None;
    };
    match e {
        StyleValueError::BadTextStroke { reason, .. } => (*reason).into(),
        StyleValueError::BadBoxShadow { .. } => {
            exact_kernel_style::style::BoxShadows::check(t).err()
        }
        StyleValueError::BadTextShadow { .. } => {
            exact_kernel_style::style::TextShadow::check(t).err()
        }
        StyleValueError::BadFontFeatures { .. } => {
            exact_kernel_style::style::FontFeatures::check(t).err()
        }
        StyleValueError::BadCornerShape { .. } => {
            exact_kernel_style::corner::CornerShape::check(t).err()
        }
        StyleValueError::BadColor { .. } => exact_color::refusal(t),
        StyleValueError::BadMaskImage { .. } => {
            exact_kernel_style::gradient::BackgroundImage::check_mask(t).err()
        }
        _ => None,
    }
}
/// The kernel's refusal of a style value, in an author's words.
pub(crate) fn describe(e: &StyleValueError) -> String {
    match e {
        StyleValueError::WrongKind { expected, .. } => format!("expected {expected}"),
        StyleValueError::BadEnv { refusal, .. } => refusal.reason().into(),
        StyleValueError::BadComparison { reason, .. } => (*reason).into(),
        StyleValueError::UnknownEnumValue { style: StyleId::FontVariantLigatures } => "expected `normal`, `none`, or a space-separated list taking at most one of each pair: `common-ligatures` or `no-common-ligatures`, `discretionary-ligatures` or `no-discretionary-ligatures`, `historical-ligatures` or `no-historical-ligatures`, `contextual` or `no-contextual`".into(),
        StyleValueError::UnknownEnumValue { style } => format!(
            "expected one of {}",
            vocab::authored_names(*style).iter().map(|name| format!("{name:?}")).collect::<Vec<_>>().join(", ")
        ),
        StyleValueError::AutoNotAdmitted { .. } => "`auto` is not admitted here".into(),
        StyleValueError::OutOfRange { style: StyleId::FontWeight } => "a weight is a whole number from 1 to 1000".into(),
        StyleValueError::OutOfRange { style: StyleId::FontSize } => "a font size is at most 3,355,443 pixels (209,715rem). Limit a responsive size with `min(6vw, 24px)`".into(),
        StyleValueError::OutOfRange { style } if crate::cx::ends_at_length(*style) => {
            "this length is at most 33,554,430 pixels (2,097,151rem)".into()
        }
        StyleValueError::OutOfRange { .. } => "out of the row's range".into(),
        StyleValueError::BadColor { .. } => "a color is a CSS colour: hex, `rgb()`, `hsl()`, `hwb()`, a named colour, `transparent`, or one in its own space: `color(display-p3 1 0 0)`, `oklch()`, `oklab()`, `lab()`, `lch()` — `light-dark(a, b)` of two, a role (`\"-exact-secondary-label\"`, `\"CanvasText\"`), or `-exact-platform-color(ios <name>Color, …, <fallback>)` written whole as a string literal".into(),
        StyleValueError::BadShapeOutside { .. } => "expected none, circle(), ellipse(), inset() with one round radius, or polygon() with at most 64 vertices; lengths are points/px or percentages".into(),
        StyleValueError::BadClipPath { .. } => "expected none, a CSS basic shape (inset, circle, ellipse, polygon), a local url(#id), or path() with valid SVG path data".into(),
        StyleValueError::BadAspectRatio { .. } => "expected auto, a ratio (`16 / 9`, or a number), or both (`auto 4 / 3`); numbers are nonnegative".into(),
        StyleValueError::BadBackgroundImage { .. } => "expected none, or up to four of linear-gradient(…), radial-gradient(…) and conic-gradient(…)".into(),
        StyleValueError::BadMaskImage { .. } => "expected none, or one linear-gradient(…), radial-gradient(…) or conic-gradient(…)".into(),
        StyleValueError::BadTextShadow { .. } => "expected none, or one shadow: <offset-x> <offset-y> [<blur>] and an optional colour".into(),
        StyleValueError::BadFontVariations { .. } => "expected normal, or up to eight axes as `\"wght\" 650, \"wdth\" 90`: a quoted four-character tag and a number".into(),
        StyleValueError::BadFontFeatures { .. } => "expected normal, or up to sixteen OpenType features as `\"cv05\", \"tnum\" 1, \"liga\" off`: a quoted four-character tag and an optional non-negative integer, `on` or `off` (CSS Fonts 4 §6.12)".into(),
        StyleValueError::BadCornerShape { .. } => "expected one to four of round, squircle, square, bevel, scoop, notch, superellipse(<number>) or -exact-continuous".into(),
        StyleValueError::BadDragTimeline { .. } => "expected none, or a `--name` and an optional axis (`x` or `y`)".into(),
        StyleValueError::BadAnimationTimeline { .. } => "expected auto, a `--name`, `scroll([nearest | root | self] [block | inline | x | y])` or `view([axis] [inset])`".into(),
        StyleValueError::BadAnimationRange { .. } => "expected a swipe range (`knee 0% knee 100%`), normal, or one or two ends, each normal, a length or percentage, or a range name (cover, contain, entry, exit, entry-crossing, exit-crossing) with an optional length or percentage (`0px 300px`, `entry 20% cover 50%`)".into(),
        StyleValueError::BadPositionTryFallbacks { .. } => "expected none, or comma-separated attempts, each one to three of flip-block, flip-inline and flip-start, applied in order; flip-x, flip-y and named rules are not implemented".into(),
        StyleValueError::BadTimelineScope { .. } => "expected none, all, or `--name`s separated by commas".into(),
        StyleValueError::BadTimelineName { .. } => "expected none or one `--name`".into(),
        StyleValueError::BadViewTimelineInset { .. } => "expected one or two of auto and a length or percentage, the start then the end".into(),
        StyleValueError::BadTransition { .. } => "unsupported transition property or invalid timing components; exact3 supports transform components, opacity, paint and SVG properties, and admitted numeric height transitions; general layout interpolation is not implemented".into(),
        StyleValueError::BadPaint { .. } => "SVG paint is `none`, `currentcolor`, or a colour (hex, `rgb()`, `hsl()`, `hwb()`, a named colour, `light-dark()`); paint servers (`url(#…)`) are refused".into(),
        StyleValueError::BadDashArray { .. } => "`stroke-dasharray` is `none` or non-negative numbers separated by spaces or commas".into(),
        StyleValueError::BadTransform { .. } => "`transform` is `none` or transform functions: matrix, translate, translateX/Y, scale, scaleX/Y, rotate (with SVG's optional centre), skew, skewX/Y; lengths in user units or px, angles in deg, rad, grad or turn".into(),
        StyleValueError::BadMarker { .. } => "a marker or a mask is `none` or `url(#id)`, naming a `marker` or a `mask`".into(),
        StyleValueError::BadFilter { .. } => "`filter` is `none`, or `url(#id)` naming a `filter` and the filter functions (blur, brightness, contrast, drop-shadow, grayscale, hue-rotate, invert, opacity, saturate, sepia), in order".into(),
        StyleValueError::BadPaintOrder { .. } => "`paint-order` is `normal`, or `fill`, `stroke` and `markers` in the order they paint".into(),
        StyleValueError::BadTransformOrigin { .. } => "`transform-origin` is one or two of left, center, right, top, bottom, a length or a percentage".into(),
        StyleValueError::BadAnimation { .. } => "not a CSS `animation` shorthand: `<name> <duration> [<easing>] [<delay>] [<count>|infinite] [<direction>] [<fill-mode>] [<play-state>]`".into(),
        StyleValueError::Unsupported { .. } => "this row has no dynamic form".into(),
        StyleValueError::BadGridTracks { .. } => "expected at most 4,096 CSS grid tracks the kernel can lay out: px, rem, %, fr, auto, min-content, max-content, calc()/min()/max()/clamp() over px, rem and %, fit-content(px or %), minmax(), repeat() (including auto-fill/auto-fit), and named lines; a length token (`var(--name)`, or its name) with one value in every app mode is its value; env() is not a track".into(),
        StyleValueError::BadGridPlacement { .. } => "expected `auto`, a nonzero or named line, or `span N`, optionally followed by `/` and a second line. A grid has at most 4,096 tracks on each axis, so an item starts at line 4,096 or before and ends at line 4,097 or before".into(),
        StyleValueError::BadTextStroke { reason, .. } => (*reason).into(),
        StyleValueError::BadSymbolPalette { .. } => "expected none, or one to three colours".into(),
        StyleValueError::BadRotateAxis { .. } => "expected an angle, and optionally an axis: `x`, `y`, `z` or three numbers".into(),
        StyleValueError::BadBoxShadow { .. } => "expected none, or shadows separated by commas: `inset? <x> <y> [<blur> [<spread>]] <colour>`".into(),
        StyleValueError::BadBackdropFilter { reason, .. } => (*reason).into(),
    }
}
/// Whether these rows are one of CSS's `<value>{1,4}` box shorthands or
/// its `<value>{1,2}` pairs, which are split into their rows the same way.
pub(crate) fn four_sided(rows: &[StyleId]) -> bool {
    box_sides::FAMILIES.iter().any(|f| rows == f)
        || super::shorthands::PAIRS.iter().any(|p| rows == p)
}
/// A literal style value is checked now by the kernel's own parser
/// (`StyleProps::set_dynamic`), so `width=true` and `align-items="middle"`
/// are refused at compile time, not at the first frame; a computed value
/// is checked by type — a number or a string (LLP 1017 P1a).
/// Whether a row can refuse a value chosen by the system's scheme.
pub(crate) fn scheme_colours(rows: &[StyleId]) -> bool {
    use exact_kernel_style::StyleCodec;
    rows.iter().any(|row| {
        matches!(
            row.codec(),
            StyleCodec::ColorValue | StyleCodec::KeywordColor | StyleCodec::Paint
        )
    })
}

/// Whether `e` reads the system's scheme.
pub(crate) fn reads_scheme(e: &Expr) -> bool {
    match e {
        Expr::Member(_, field, _) if field == "prefersColorScheme" => true,
        Expr::Member(inner, _, _) | Expr::Unary(_, inner, _) | Expr::Some(inner, _) => {
            reads_scheme(inner)
        }
        Expr::Binary(_, l, r, _) => reads_scheme(l) || reads_scheme(r),
        Expr::Ternary(c, y, n, _) => reads_scheme(c) || reads_scheme(y) || reads_scheme(n),
        Expr::Call(_, args, _) => args.iter().any(reads_scheme),
        _ => false,
    }
}

/// A colour chosen by branching on the system's scheme (LLP 1069.000 D1,
/// amending LLP 1034 D3): refused, naming the `light-dark()` pair that
/// does the same as a host repaint instead of a recommit on every
/// appearance change — and that follows the app's own `setScheme`, which
/// `prefersColorScheme` does not.
pub(crate) fn scheme_colour(a: &Attr, rows: &[StyleId]) -> Result<(), LowerError> {
    let Expr::Ternary(cond, yes, no, span) = style_input(&a.value) else {
        return Ok(());
    };
    if !scheme_colours(rows) || !reads_scheme(cond) {
        return Ok(());
    }
    let pair = match (yes.as_ref(), no.as_ref()) {
        (Expr::Str(y, _), Expr::Str(n, _)) => {
            let (dark, light) = match cond.as_ref() {
                Expr::Binary(contract_syntax::BinOp::Eq, _, r, _) if matches!(r.as_ref(), Expr::Str(v, _) if v == "light") => {
                    (n, y)
                }
                Expr::Binary(contract_syntax::BinOp::Ne, _, r, _) if matches!(r.as_ref(), Expr::Str(v, _) if v == "dark") => {
                    (n, y)
                }
                _ => (y, n),
            };
            format!("`{}=\"light-dark({light}, {dark})\"`", a.name)
        }
        _ => format!("`{}=\"light-dark(<light>, <dark>)\"`", a.name),
    };
    err(
        "lower-scheme-color",
        format!(
            "`{}` is chosen by `prefersColorScheme`, which costs a recommit on every appearance change and ignores the app's `setScheme`; write {pair}, which the host resolves",
            a.name
        ),
        *span,
    )
}
/// Whether `e` puts a `-exact-platform-color(` literal into a value it computes.
fn builds_platform_color(e: &Expr) -> bool {
    let named = |t: &str| t.contains("-exact-platform-color(");
    let written = match e {
        Expr::Str(t, _) => named(t),
        Expr::Template(parts, _) => parts
            .iter()
            .any(|p| matches!(p, contract_syntax::TemplatePart::Text(t) if named(t))),
        _ => false,
    };
    written || e.operands().any(builds_platform_color)
}
#[derive(Default)]
pub(crate) struct Anchors {
    names: std::collections::BTreeSet<String>,
    references: Vec<(String, Span)>,
}

impl Anchors {
    pub fn record(
        &mut self,
        attrs: &[Attr],
        platform: Option<&str>,
        has_box: bool,
    ) -> Result<(), LowerError> {
        for a in attrs {
            let key = a.name.as_str();
            match key {
                "position-anchor" | "position-area" | "position-try-fallbacks"
                    if !attrs.iter().any(|a| a.name == "popover") =>
                {
                    return err("lower-css-position-area", format!("`{key}` belongs on a `popover` only. Add `popover=\"auto\"` or remove `{key}`."), a.span);
                }
                "anchor-name" | "position-anchor" => {}
                _ => continue,
            }
            let works =
                |p: &str| matches!(p, "web" | "ios" | "macos" | "linux" | "android" | "windows");
            if let Some(platform) = platform.filter(|p| !works(p)) {
                return err("lower-attr-tag", format!("`{key}` works on the web, iOS, macOS, Linux, Android and Windows, not on {platform}. Remove `anchor-name` and `position-anchor` to anchor the popover to its button."), a.span);
            }
            if key == "position-anchor" && platform == Some("android") {
                for a in attrs {
                    let why = match (a.name.as_str(), &a.value) {
                        ("position-area", value) if !matches!(value, Expr::Str(..)) => {
                            "Beside `position-anchor`, Android takes one literal `position-area`. Write the value itself."
                        }
                        ("role", Expr::Str(role, _)) if role == "alertdialog" => {
                            "Android shows a `role=\"alertdialog\"` popover as a system alert in the middle of the screen. Remove `position-anchor`."
                        }
                        _ => continue,
                    };
                    return err("lower-attr-value", why.to_string(), a.span);
                }
            }
            if !has_box {
                return err(
                    "lower-attr-tag",
                    format!("Put `{key}` on an element with a box."),
                    a.span,
                );
            }
            let name = match &a.value {
                Expr::Str(s, _)
                    if s.starts_with("--")
                        && s.len() > 2
                        && s.chars().all(|c| {
                            c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii()
                        }) =>
                {
                    s
                }
                _ => {
                    return err(
                        "lower-attr-value",
                        format!("Use one literal dashed name for `{key}`, such as `--field`."),
                        a.span,
                    )
                }
            };
            if key == "anchor-name" {
                self.names.insert(name.clone());
            } else {
                self.references.push((name.clone(), a.span));
            }
        }
        Ok(())
    }

    pub fn check(&self) -> Result<(), LowerError> {
        for (name, span) in &self.references {
            if !self.names.contains(name) {
                return err("lower-attr-value", format!("`position-anchor=\"{name}\"` has no matching box. Add `anchor-name=\"{name}\"` to the field or omit `position-anchor` to use the button."), *span);
            }
        }
        Ok(())
    }
}
/// A keyword CSS defines that no presenter builds: the row's reason, then
/// the keywords an author may write instead.
fn refused_keyword(row: StyleId, name: &str, v: &str, span: Span) -> Result<(), LowerError> {
    let (id, why) = match row {
        // @ref LLP 1115.000 D11.6 — `text` and `all` are honoured where a
        // host has text selection (the web, macOS, iOS).
        StyleId::UserSelect => ("lower-css-user-select", "it keeps a selection from leaving its element, and the native presenters' text selection ownership has no such bound"),
        StyleId::WrapFlow => ("lower-attr-value", "CSS Exclusions defines it, and exact3 v1 builds `both` (an exclusion) and `auto` (none)"),
        StyleId::ContentVisibility => ("lower-attr-value", "it removes content from find-in-page and the accessibility tree"),
        _ => ("lower-attr-value", "no presenter builds it"),
    };
    err(
        id,
        format!(
            "`{name}=\"{v}\"` is not implemented: {why}. Write one of {}",
            vocab::authored_names(row).join(", ")
        ),
        span,
    )
}
/// Refuse `paragraphDirs` except on a `textarea` with a literal
/// `markup="markdown"`, whose editor draws each line of the source as a
/// paragraph (LLP 1045 D11).
pub(crate) fn check_paragraph_dirs(tag: &str, attrs: &[Attr]) -> Result<(), LowerError> {
    let Some(a) = attrs.iter().find(|a| a.name == "paragraphDirs") else {
        return Ok(());
    };
    let markdown = attrs.iter().any(|a| {
        a.name == "markup" && matches!(&a.value, Expr::Str(word, _) if word == "markdown")
    });
    if tag == "textarea" && markdown {
        return Ok(());
    }
    err(
        "lower-paragraph-dirs-field",
        "`paragraphDirs` belongs on a `textarea` with `markup=\"markdown\"`: its words are the base directions of the Markdown editor's lines. A whole text or field takes one with `direction`",
        a.span,
    )
}

/// A written literal with no font dependency has the same verdict throughout
/// one view lowering. A new pass may install a different design.
#[derive(Default)]
pub(crate) struct LiteralStyles {
    numbers: HashSet<(usize, u64)>,
    strings: HashMap<usize, HashSet<Box<str>>>,
}

impl crate::Lowerer<'_> {
    pub(crate) fn check_style_binding(
        &mut self,
        a: &Attr,
        rows: &[StyleId],
        ty: &Ty,
        fonts: &[FontUse],
        scope: &Scope,
    ) -> Result<(), LowerError> {
        let check = |lower: &Self| lower.check_style(a, rows, ty, fonts, scope);
        if !a.written || !fonts.is_empty() || !matches!(a.value, Expr::Number(..) | Expr::Str(..)) {
            return check(self);
        }
        let Some(i) = crate::style_names::position(&a.name) else {
            return check(self);
        };
        // A shorthand can send the same value to different subsets of its rows.
        if !matches!(crate::style_names::STYLE_NAMES[i].2, tags::AttrTarget::Styles(ids) if ids == rows)
        {
            return check(self);
        }
        match (&a.value, ty) {
            (Expr::Str(s, _), Ty::String) => {
                if !self
                    .cx
                    .literals
                    .strings
                    .get(&i)
                    .is_some_and(|set| set.contains(s.as_str()))
                {
                    check(self)?;
                    self.cx
                        .literals
                        .strings
                        .entry(i)
                        .or_default()
                        .insert(s.as_str().into());
                }
            }
            (Expr::Number(n, _), Ty::Number) => {
                let key = (i, n.to_bits());
                if !self.cx.literals.numbers.contains(&key) {
                    check(self)?;
                    self.cx.literals.numbers.insert(key);
                }
            }
            _ => return check(self),
        }
        Ok(())
    }

    /// `check_style_value` with this lowering's shapes.
    pub(crate) fn check_style(
        &self,
        a: &Attr,
        rows: &[StyleId],
        ty: &Ty,
        fonts: &[FontUse],
        scope: &Scope,
    ) -> Result<(), LowerError> {
        let check = |attr: &Attr| {
            check_style_value(&self.cx, attr, rows, ty, fonts, scope, &self.types.shapes)
        };
        check(a)?;
        if matches!(rows.first(), Some(StyleId::RowGap | StyleId::ColumnGap)) && ty.is_string() {
            self.check_gap_results(a, check)?;
        }
        Ok(())
    }
}

/// Rewrite only the literal results. Plan `none` waives every container edge,
/// so the authored `none` that respects all edges becomes `auto`.
pub(super) fn safe_area_ignore(value: &Expr) -> Result<(Expr, bool), LowerError> {
    match style_input(value) {
        Expr::Ternary(condition, yes, no, span) => {
            let (yes, align_yes) = safe_area_ignore(yes)?;
            let (no, align_no) = safe_area_ignore(no)?;
            Ok((
                Expr::Ternary(condition.clone(), Box::new(yes), Box::new(no), *span),
                align_yes || align_no,
            ))
        }
        Expr::Str(words, span) if words == "none" => Ok((Expr::Str("auto".into(), *span), false)),
        Expr::Str(words, span) if let Some(policy) = exact_kernel_style::safe_area::Ignore::parse(words) => {
            let wire = if words.split_ascii_whitespace().any(|s| matches!(s, "container" | "keyboard")) {
                words.clone()
            } else {
                format!("container keyboard {words}")
            };
            Ok((Expr::Str(wire, *span), policy.align_bottom))
        }
        _ => err("lower-attr-value", "`-exact-safe-area-ignore` takes none or distinct literal regions (container, keyboard) and edges (top, right, bottom, left), with `align bottom` only after a bottom-only request", value.span()),
    }
}

pub(crate) fn check_style_value(
    cx: &crate::cx::LowerCx,
    a: &Attr,
    rows: &[StyleId],
    ty: &Ty,
    fonts: &[FontUse],
    scope: &Scope,
    shapes: &Shapes,
) -> Result<(), LowerError> {
    if a.name == "-exact-additional-safe-area" {
        return additional(&a.value, None, false).map(|_| ());
    }
    if a.name == "-exact-safe-area-padding" {
        return safe_area_padding(&a.value).map(|_| ());
    }
    if a.name == "-exact-safe-area-ignore" {
        return safe_area_ignore(&a.value).map(|_| ());
    }
    // Bytecode inference can join a missing arm with an unknown inner
    // choice as option<?>. In a style, a missing arm clears the row.
    let inferred = match ty {
        Ty::Option(inner)
            if **inner == Ty::Unknown
                && matches!(
                    a.value,
                    Expr::None(_) | Expr::Ternary(..) | Expr::Let { .. }
                ) =>
        {
            contract_types::style_value(&a.value, scope, shapes).ok()
        }
        _ => None,
    };
    let ty = inferred.as_ref().unwrap_or(ty);
    // A pin names the design's axes, which the runner resolves (LLP 1121 D5).
    let syntax = row_syntax(rows);
    if syntax == StyleSyntax::ModePins {
        return crate::theme::mode_pins(cx, a);
    }
    // A length or number token in a row of another kind (LLP 1121 D3).
    let check = |alt: &Attr| {
        let ty = match alt.value {
            Expr::Number(..) => Ty::Number,
            _ => Ty::String,
        };
        style_value(cx, alt, rows, &ty, fonts, scope, shapes, syntax)
    };
    crate::theme::measure_row(cx, a, rows, ty.is_string(), &check)?;
    // A name the design lacks, or a colour token in another row (LLP 1121 D3).
    style_value(cx, a, rows, ty, fonts, scope, shapes, syntax).map_err(|e| {
        crate::theme::token_error(cx, a, rows, e, |value| {
            check(&Attr { value, ..a.clone() }).is_ok()
        })
    })
}

// A substitution can add digits, but cannot remove a decimal point or a unit.
fn possible_z_index(parts: &[TemplatePart]) -> bool {
    let literal: String = parts
        .iter()
        .filter_map(|part| match part {
            TemplatePart::Text(s) => Some(s.as_str()),
            TemplatePart::Expr(_) => None,
        })
        .collect();
    let text = literal.trim_ascii();
    if text
        .strip_prefix(['+', '-'])
        .unwrap_or(text)
        .bytes()
        .all(|b| b.is_ascii_digit())
    {
        return true;
    }
    // A hole can supply any missing letters of the keyword.
    let mut keyword = "auto".bytes();
    text.bytes()
        .all(|b| keyword.any(|c| b.eq_ignore_ascii_case(&c)))
}

pub(crate) fn shadow_text(a: &Attr, span: Span) -> LowerError {
    LowerError {
        id: "lower-attr-type",
        message: format!("`{}` takes a string, as CSS writes a shadow", a.name),
        span,
    }
}

fn style_value(
    cx: &crate::cx::LowerCx,
    a: &Attr,
    rows: &[StyleId],
    ty: &Ty,
    fonts: &[FontUse],
    scope: &Scope,
    shapes: &Shapes,
    syntax: StyleSyntax,
) -> Result<(), LowerError> {
    match syntax {
        StyleSyntax::ContentVisibility => {
            crate::containment::check_content_visibility(&a.value, &a.name, a.span)?
        }
        StyleSyntax::PortableKeywords => super::shorthands::portable_literal(&a.value, &a.name)?,
        _ => {}
    }
    if syntax == StyleSyntax::Sides {
        if let Some(sides) = super::shorthands::sides(&a.name, &a.value)? {
            for (row, value) in rows.iter().zip(sides) {
                let side = Attr {
                    name: a.name.clone(),
                    value,
                    span: a.span,
                    written: a.written,
                };
                let rows = std::slice::from_ref(row);
                check_style_value(cx, &side, rows, ty, fonts, scope, shapes)?;
            }
            return Ok(());
        }
    }
    scheme_colour(a, rows)?;
    // Validate every authored literal result, including inactive branches.
    // Only the whole expression is type-checked here: match arms bind their
    // own local names, which the type pass resolves in the proper scope.
    let mut pending: Vec<(&Expr, Span)> = Vec::new();
    let mut current = (&a.value, a.span);
    loop {
        let (value, span) = enum_argument(current.0).map_or(current, |arg| (arg, arg.span()));
        match value {
            Expr::Ternary(_, yes, no, _) => {
                pending.push((no, no.span()));
                pending.push((yes, yes.span()));
            }
            Expr::Match { some, none, .. } => {
                pending.push((none, none.span()));
                pending.push((some, some.span()));
            }
            Expr::EnumMatch { arms, .. } => {
                pending.extend(arms.iter().rev().map(|arm| (&arm.body, arm.body.span())));
            }
            Expr::Let { body, .. } => pending.push((body, body.span())),
            // @ref LLP 1095 D3 — a plan's platform colours are its literals:
            // never built from a template, a concatenation or a call. A
            // metric's name is the compiler's alone (LLP 1115.002 D6).
            Expr::Str(..) => crate::metrics::refuse_authored(a, value, span)?,
            other if builds_platform_color(other) => {
                return err(
                    "lower-platform-color-literal",
                    format!("`{}`: write `-exact-platform-color(…)` whole, as a string literal (a branch of `?:` or `match` may be one); it is never built from a template, a concatenation or data, so the platform colours a plan names are fixed when it compiles", a.name),
                    span,
                );
            }
            _ => {}
        }
        if let Expr::Template(parts, _) = value {
            if rows.contains(&StyleId::ZIndex) && !possible_z_index(parts) {
                return err(
                    "lower-attr-value",
                    "Write `z-index` as an integer or `auto`, for example `z-index=2`",
                    value.span(),
                );
            }
            // Refuse gradient functions named in a template as in a literal. Otherwise a
            // native host can drop the computed gradient while a browser paints it.
            if rows.contains(&StyleId::BackgroundImage) || rows.contains(&StyleId::MaskImage) {
                let text: String = parts
                    .iter()
                    .map(|p| match p {
                        contract_syntax::TemplatePart::Text(t) => t.as_str(),
                        contract_syntax::TemplatePart::Expr(_) => " ",
                    })
                    .collect();
                if let Some(why) = exact_kernel_style::gradient::refused_function(&text) {
                    return err(
                        "lower-attr-value",
                        format!("`{}=…`: {why} — no host but the browser paints it, so the native ones would drop it", a.name),
                        span,
                    );
                }
            }
        }
        // @ref LLP 1043.000 §3 D1 — keep the full wire vocabulary, narrow authoring.
        if let Expr::Str(v, _) = value {
            // @ref LLP 1081 D2 — an old spelling is refused with its new one.
            if let Some((old, new)) = crate::style_names::renamed_token(v, rows) {
                return err(
                    "lower-attr-value",
                    format!("`{old}` is spelled `{new}`: `{}=\"{v}\"`", a.name),
                    span,
                );
            }
            // @ref LLP 1081 D5 — `--exact-*` names are the web host's own,
            // but for the safe area an author reads (LLP 1123 D9).
            if v.as_bytes().windows(8).enumerate().any(|(i, w)| {
                w.eq_ignore_ascii_case(b"--exact-") && {
                    let suffix = &v[i + 2..];
                    let end = suffix.find(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
                    !crate::var_tokens::host_property(&suffix[..end.unwrap_or(suffix.len())])
                }
            }) {
                return err(
                    "lower-attr-value",
                    format!("`--exact-*` names are the host's own; write the author's `-exact-` name: `{}=\"{v}\"`", a.name),
                    span,
                );
            }
        }
        if syntax == StyleSyntax::IntrinsicHeight
            && !matches!(
                value,
                Expr::Ternary(..) | Expr::Match { .. } | Expr::EnumMatch { .. } | Expr::Let { .. }
            )
        {
            crate::containment::check_contain_intrinsic_height_leaf(value, &a.name, span)?;
            let Some(next) = pending.pop() else {
                return Ok(());
            };
            current = next;
            continue;
        }
        if let Expr::Str(v, _) = value {
            // @ref LLP 1043.000 §3 D1 — the schema's `refused` keywords, which
            // the wire keeps and `contract vocab` leaves out.
            if let Some(row) = rows
                .iter()
                .find(|row| row.refused_enum_names().contains(&v.trim()))
            {
                return refused_keyword(*row, &a.name, v.trim(), span);
            }
            if rows.contains(&StyleId::PositionArea)
                && !StyleId::PositionArea.enum_names().contains(&v.trim())
            {
                return err("lower-css-position-area", format!("`position-area=\"{v}\"`: exact3 places an invoker's popover in a subset of CSS `position-area`: {}", StyleId::PositionArea.enum_names().join(", ")), span);
            }
            if rows.contains(&StyleId::FlexBasis)
                && matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "content" | "min-content" | "max-content" | "fit-content"
                )
            {
                return err("lower-flex-basis", format!("CSS flex-basis `{v}` requires intrinsic basis sizing; exact3 dimension rows represent auto, lengths and percentages, and do not implement that intrinsic sizing mode. Use auto for a basis taken from the main-size property"), span);
            }
            if rows.contains(&StyleId::Transition) {
                if let Err(reason) = exact_motion::Transitions::parse(v) {
                    let supported = "translate, scale, rotate, opacity, visibility; color, background-color, border-color (and each side), -exact-tint-color, box-shadow; SVG fill, stroke, stroke-dashoffset, r, cx, cy, x, y, rx, ry, d; numeric height on admitted height owners; filter and transform on the web";
                    let why = match reason {
                        exact_motion::ParseError::UnknownProperty(property) => {
                            crate::motion::layout_property_refusal(&property, supported).unwrap_or_else(|| format!("`{property}` is not a supported transition property: transitions animate {supported}"))
                        }
                        other => format!("invalid transition components: {other}; supported properties: {supported}"),
                    };
                    return err(
                        "lower-attr-value",
                        format!("`transition=\"{v}\"`: {why}"),
                        span,
                    );
                }
            }
            // @ref LLP 1053 §0 G4 — the rest of CSS's list, refused by name.
            if rows.contains(&StyleId::FontVariantNumeric) {
                if let Some(word) = v.split_ascii_whitespace().find(|w| {
                    matches!(
                        *w,
                        "lining-nums"
                            | "oldstyle-nums"
                            | "proportional-nums"
                            | "diagonal-fractions"
                            | "stacked-fractions"
                            | "ordinal"
                            | "slashed-zero"
                    )
                }) {
                    return err("lower-attr-value", format!("`font-variant-numeric: {word}` is CSS, but exact3 implements only `normal` and `tabular-nums`"), span);
                }
            }
            // @ref LLP 1066, LLP 1077 — the kernel's parse says why, by name.
            // A shadow token's name: its values were checked as this row's
            // (`theme::measure_row`), not the name's own text.
            // A metric's name in a sheet the compiler wrote is its platform's value (LLP 1115.002 D6).
            let is_token = || {
                crate::theme::measure_named(cx, v).is_some()
                    || (!a.written && exact_kernel_style::style::metrics::sheet(v).is_some())
            };
            let why = if rows.contains(&StyleId::BackgroundImage) && !is_token() {
                exact_kernel_style::gradient::BackgroundImage::check(v).err()
            } else if rows.contains(&StyleId::MaskImage) && !is_token() {
                exact_kernel_style::gradient::BackgroundImage::check_mask(v).err()
            } else if rows.contains(&StyleId::TextShadow) && !is_token() {
                exact_kernel_style::style::TextShadow::check(v).err()
            } else if rows.contains(&StyleId::CornerShape) && !is_token() {
                exact_kernel_style::corner::CornerShape::check(v).err()
            } else {
                None
            };
            if let Some(why) = why {
                return err(
                    "lower-attr-value",
                    format!(
                        "`{}=\"{v}\"`: {why}{}",
                        a.name,
                        edits::role_hint(v, false)
                            .map(|e| format!("; {}", e.clause()))
                            .unwrap_or_default()
                    ),
                    span,
                );
            }
            if rows.contains(&StyleId::TextIndent)
                && crate::theme::measure_named(cx, v).is_none()
                && (v.trim().ends_with('%')
                    || v.split_ascii_whitespace().any(|word| {
                        word.eq_ignore_ascii_case("hanging")
                            || word.eq_ignore_ascii_case("each-line")
                    }))
            {
                return err("lower-attr-value", format!("`text-indent=\"{v}\"`: exact3 implements a length (a number of pixels, or `rem` or `em`; negative hangs the first line); a percentage of the containing block and the `hanging` and `each-line` keywords are not implemented. For a hanging indent write a negative length with the same `padding-left`"), span);
            }
            // @ref LLP 1093 §1 — each refused by what it would need.
            if let Some(why) = multicol_value(rows, v.trim()) {
                return err(
                    "lower-attr-value",
                    format!("`{}=\"{v}\"`: {why}", a.name),
                    span,
                );
            }
            // @ref LLP 1019 D12: WebKit's keywords no native host draws.
            if rows.contains(&StyleId::FontSmoothing)
                && matches!(v.trim(), "none" | "subpixel-antialiased")
            {
                return err("lower-attr-value", format!("`{}=\"{v}\"`: exact3 implements `auto` and `antialiased`; `none` (aliased glyphs) and `subpixel-antialiased` are not implemented. `auto` is the platform's own smoothing", a.name), span);
            }
            // @ref LLP 1034 §8: `light` or `dark`. CSS's `normal` means the
            // page's schemes, not the parent's, and `light dark` and `only`
            // ask a browser to choose: none is implemented; leaving the
            // attribute off follows the surrounding scheme.
            if rows.contains(&StyleId::ColorScheme) && !matches!(v.trim(), "light" | "dark") {
                return err("lower-attr-value", format!("`color-scheme=\"{v}\"`: exact3 implements `light` and `dark` on a subtree; leave it off to follow the surrounding scheme. CSS's `normal`, `light dark` and `only` are not implemented. A Theme setting (Auto, Light, Dark) is `setScheme(\"system\" | \"light\" | \"dark\")` in the action; `color-scheme` fixes a subtree's scheme"), span);
            }
            if rows.contains(&StyleId::ShapeMargin) && v.trim().ends_with('%') {
                return err("lower-attr-value", "percentage `shape-margin` is not implemented in exact3 v1; use a nonnegative length in points/px", span);
            }
        }
        // @ref LLP 1093 D4 — a positive integer, as CSS says.
        if (rows.contains(&StyleId::Widows) || rows.contains(&StyleId::Orphans))
            && numeric_literal(value).is_some_and(|n| n < 1.0)
        {
            return err(
                "lower-attr-value",
                format!("`{}` is a positive integer", a.name),
                span,
            );
        }
        if let Some(why) = numeric_literal(value).and_then(|n| press_refusal(rows, n, &a.name)) {
            return err("lower-attr-value", why, span);
        }
        // @ref LLP 1064 D1 — a shadow is text; a number is no shadow.
        if rows.contains(&StyleId::BoxShadow)
            && (numeric_literal(value).is_some()
                || (std::ptr::eq(value, &a.value) && matches!(ty, Ty::Number)))
        {
            return Err(shadow_text(a, span));
        }
        // The compiler checks every row's grammar (LLP 1053.000 §2).
        let literal = match value {
            expr if numeric_literal(expr).is_some() => {
                Some(StyleValue::Number(numeric_literal(expr).unwrap()))
            }
            Expr::Str(s, _) => Some(
                // A keyword row's `auto` stays text (as in the runner): an
                // enum's, or one of a row of keyword bits (`-exact-safe-area`).
                // Other codecs retain their existing dimension/keyword handling.
                // A keyword is ASCII case-insensitive, as the runner reads it.
                if s.trim_matches(['\t', '\n', '\u{c}', '\r', ' '])
                    .eq_ignore_ascii_case("auto")
                    && !rows.iter().all(|row| !row.enum_names().is_empty())
                {
                    StyleValue::Auto
                } else if let Some(pct) = s.strip_suffix('%').and_then(exact_num::css_f64) {
                    StyleValue::Percent(pct)
                } else {
                    StyleValue::Text(s.as_str().into())
                },
            ),
            Expr::Bool(b, _) if rows == [StyleId::AllowsTightening] => {
                Some(StyleValue::Text(b.to_string().into()))
            }
            Expr::Bool(b, _) => {
                return err(
                    "lower-attr-value",
                    format!(
                        "`{}={b}` — a style value is a number or a string, not a bool",
                        a.name
                    ),
                    span,
                )
            }
            _ => None,
        };
        match literal {
            Some(v) => {
                let mut cache = cx.style_cache.borrow_mut();
                for row in rows {
                    // `unset`, or `inherit` on an inherited row: the row is
                    // cleared where it binds.
                    if v.unsets(*row) {
                        continue;
                    }
                    if matches!(&v, StyleValue::Text(t) if t.trim().eq_ignore_ascii_case("inherit"))
                    {
                        return err(
                            "lower-attr-value",
                            format!(
                                "`{}=\"inherit\"`: `{}` does not inherit, and exact3 inherits only the rows CSS inherits; write the value",
                                a.name, a.name
                            ),
                            span,
                        );
                    }
                    if let Err(e) = cache.check(*row, &v, cx.web_target) {
                        let ranged = matches!(e, StyleValueError::OutOfRange { .. });
                        let at_value = box_sides::FAMILIES.iter().any(|family| {
                            matches!(
                                family[0],
                                StyleId::BorderWidthTop
                                    | StyleId::BorderRadiusTopLeft
                                    | StyleId::ScrollPaddingTop
                            ) && family.contains(row)
                        });
                        let span = if ranged || at_value || *row == StyleId::ZIndex {
                            value.span()
                        } else {
                            span
                        };
                        // @ref LLP 1116.014 D1 — the edit leads when the fix is one.
                        if let Some(edit) = edits::value_edit(&a.name, value, rows, &e) {
                            return err("lower-attr-value", edit, span);
                        }
                        let hint = match value {
                            // A notification haptic reports a task's outcome, which a
                            // press has not had at touch-down.
                            Expr::Str(t, _) if rows == [StyleId::PressHaptic] && matches!(t.as_str(), "success" | "warning" | "error") => {
                                Some(format!("; \"{t}\" is an outcome, which a press has not had at touch-down: play it from the action that has it, `haptic(\"{t}\")`"))
                            }
                            Expr::Str(t, _) => {
                                edits::role_hint(t, false).map(|e| format!("; {}", e.clause()))
                            }
                            _ => None,
                        };
                        return err(
                            "lower-attr-value",
                            format!(
                                "`{}={}` is not a valid `{}`: {}{}",
                                a.name,
                                literal_text(value),
                                a.name,
                                crate::svg::animation_reason(&e, value)
                                    .or_else(|| named(&e, &v).map(String::from))
                                    .unwrap_or_else(|| describe(&e)),
                                hint.unwrap_or_default()
                            ),
                            span,
                        );
                    }
                }
                if let (StyleSyntax::Grid, false, Expr::Str(text, at)) =
                    (syntax, cx.web_target, value)
                {
                    if text.contains(['%', '(']) {
                        style_syntax::check_grid_tracks(&a.name, text, *at)?;
                    }
                }
            }
            None if rows == [StyleId::AllowsTightening] && matches!(ty, Ty::Bool) => {}
            None if std::ptr::eq(value, &a.value)
                && !matches!(ty, Ty::Number | Ty::String | Ty::Enum(_) | Ty::Unknown) =>
            {
                return err(
                    "lower-attr-type",
                    format!(
                        "`{}` takes a number or a string; this expression is `{ty}`",
                        a.name
                    ),
                    span,
                );
            }
            _ => {}
        }
        // A malformed call gets the row's own diagnostic before spelling suggestions.
        if let Expr::Str(text, _) = value {
            if rows
                .iter()
                .any(|row| crate::theme::scan::colour_codec(*row))
            {
                if let Some(message) = exact_forma::platform_colour_refusal(text) {
                    return err("lower-attr-value", message, span);
                }
            }
        }
        for font in fonts {
            if rows.contains(&StyleId::FontStyle) {
                let requested = match value {
                    Expr::Str(s, _) if s == "normal" => Some(false),
                    Expr::Str(s, _) if s == "italic" => Some(true),
                    _ => None,
                };
                if let Some(italic) = requested {
                    if !font
                        .font
                        .faces
                        .iter()
                        .any(|(_, face_italic)| *face_italic == italic)
                    {
                        return err(
                            "lower-font-face",
                            format!(
                                "this family declares no real {} face; v1 never synthesizes one",
                                if italic { "italic" } else { "normal" }
                            ),
                            span,
                        );
                    }
                }
            }
            if rows.contains(&StyleId::FontWeight) {
                if let (Expr::Number(weight, _), Some(italic)) = (value, font.italic) {
                    if *weight >= 600.0
                        && !font.font.faces.iter().any(|(face_weight, face_italic)| {
                            *face_italic == italic && *face_weight >= 600
                        })
                    {
                        return err(
                            "lower-font-face",
                            format!(
                                "this family has no real {} face for font-weight={weight}; v1 never synthesizes one",
                                if italic { "italic bold" } else { "bold" }
                            ),
                            span,
                        );
                    }
                }
            }
        }
        let Some(next) = pending.pop() else { break };
        current = next;
    }
    // A metric in a sheet the compiler wrote is a string that every host
    // reads as its platform's number (LLP 1115.002 D6).
    let metric = !a.written && crate::metrics::names(&a.value);
    // So is a number token's name, which the runner reads as its number
    // (LLP 1121 D3).
    // A computed string may name one too, when the design has one (D7).
    let token = crate::theme::names_measures(cx, &a.value)
        || crate::theme::number_tokens(cx)
            && rows.iter().all(|r| {
                exact_kernel_style::style::theme::admits(
                    exact_kernel_style::style::theme::Kind::Number,
                    *r,
                )
            });
    if !metric
        && !token
        && !rows
            .iter()
            .any(|row| exact_kernel_style::style::takes_text(*row))
    {
        let offending = computed_string_arm(&a.value, scope, shapes, rows, &[]).or_else(|| {
            (ty.is_string()
                && !css_wide_branches(&a.value, rows)
                && !matches!(a.value, Expr::EnumMatch { .. }))
            .then(|| (a.value.span(), enum_member(ty)))
        });
        if let Some((span, member)) = offending {
            if let Some(member) = member {
                // A forwarded prop can carry the caller's span. Keep the
                // binding's location for a whole value and the arm's for a choice.
                let span = if span == style_input(&a.value).span() {
                    a.span
                } else {
                    span
                };
                return err(
                    "lower-attr-type",
                    format!(
                        "`{}` takes a number. Map the string enum member {member:?} to a numeric value.",
                        a.name
                    ),
                    span,
                );
            }
            return err(
                "lower-attr-type",
                format!(
                    "`{}` takes a number in every branch; this arm is `string`, which a native host does not read on this row",
                    a.name
                ),
                span,
            );
        }
    }
    Ok(())
}
fn css_wide_branches(e: &Expr, rows: &[StyleId]) -> bool {
    match e {
        Expr::Str(s, _) => rows
            .iter()
            .all(|row| StyleValue::Text(s.as_str().into()).unsets(*row)),
        Expr::Ternary(_, yes, no, _) => css_wide_branches(yes, rows) && css_wide_branches(no, rows),
        Expr::Match { some, none, .. } => {
            css_wide_branches(some, rows) && css_wide_branches(none, rows)
        }
        Expr::EnumMatch { arms, .. } => arms.iter().all(|arm| css_wide_branches(&arm.body, rows)),
        Expr::Let { body, .. } | Expr::Typed(body, _, _) => css_wide_branches(body, rows),
        _ => false,
    }
}

fn enum_member(ty: &Ty) -> Option<String> {
    match ty {
        Ty::Enum(members) => members.first().cloned(),
        _ => None,
    }
}

#[derive(Clone)]
struct Bound<'a> {
    name: &'a str,
    value: Option<&'a Expr>,
    scope: Scope,
    checked: Rc<Cell<bool>>,
}
fn computed_string_arm<'a>(
    e: &'a Expr,
    scope: &Scope,
    shapes: &Shapes,
    rows: &[StyleId],
    bound: &[Bound<'a>],
) -> Option<(Span, Option<String>)> {
    #[cfg(test)]
    tests::record_string_arm_visit();
    match e {
        Expr::Ternary(_, yes, no, _) => computed_string_arm(yes, scope, shapes, rows, bound)
            .or_else(|| computed_string_arm(no, scope, shapes, rows, bound)),
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => {
            let ty = match scope.probe(subject, shapes) {
                Ok(Ty::Option(inner)) => *inner,
                Err(("type-branches", span)) => return Some((span, None)),
                _ => Ty::Unknown,
            };
            let mut inner = scope.clone();
            inner.push(vec![(var.clone(), Ref::Local(0), ty)]);
            let mut bound_some = bound.to_vec();
            bound_some.push(Bound {
                name: var,
                value: None,
                scope: scope.clone(),
                checked: Rc::default(),
            });
            computed_string_arm(some, &inner, shapes, rows, &bound_some)
                .or_else(|| computed_string_arm(none, scope, shapes, rows, bound))
        }
        Expr::Let {
            name, value, body, ..
        } => {
            let ty = scope.probe(value, shapes).unwrap_or(Ty::Unknown);
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), ty)]);
            let mut bound_body = bound.to_vec();
            bound_body.push(Bound {
                name,
                value: Some(value),
                scope: scope.clone(),
                checked: Rc::default(),
            });
            computed_string_arm(body, &inner, shapes, rows, &bound_body)
        }
        Expr::Ident(name, _) => {
            if let Some(index) = bound.iter().rposition(|binding| binding.name == name) {
                let binding = &bound[index];
                if let Some(value) = binding.value {
                    // The first offending arm ends the walk. Only a successful check can recur.
                    if binding.checked.replace(true) {
                        return None;
                    }
                    return computed_string_arm(
                        value,
                        &binding.scope,
                        shapes,
                        rows,
                        &bound[..index],
                    );
                }
            }
            let ty = scope.probe(e, shapes).ok()?;
            ty.is_string().then(|| (e.span(), enum_member(&ty)))
        }
        Expr::Typed(inner, _, _) => computed_string_arm(inner, scope, shapes, rows, bound),
        Expr::Str(s, _)
            if rows
                .iter()
                .all(|row| StyleValue::Text(s.as_str().into()).unsets(*row)) =>
        {
            None
        }
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => {
            let mut found = None;
            contract_types::each_match_arm(
                subject,
                outcome.as_deref(),
                arms,
                *span,
                scope,
                shapes,
                |body, inner| {
                    if found.is_none() {
                        found = computed_string_arm(body, inner, shapes, rows, bound);
                    }
                    Ok(())
                },
            )
            .ok()?;
            found
        }
        _ => match scope.probe(e, shapes) {
            Ok(ty) if ty.is_string() => Some((e.span(), enum_member(&ty))),
            Err(("type-branches", span)) => Some((span, None)),
            _ => None,
        },
    }
}
/// The string literals `e` can be: itself, or the arms of a `?:`, `match` or `let`.
pub(crate) fn string_leaves<'e>(e: &'e Expr, out: &mut Vec<(&'e str, Span)>) {
    match e {
        Expr::Str(s, span) => out.push((s, *span)),
        Expr::Ternary(_, a, b, _)
        | Expr::Match {
            some: a, none: b, ..
        } => {
            string_leaves(a, out);
            string_leaves(b, out);
        }
        Expr::Let { body: inner, .. } | Expr::Typed(inner, _, _) => string_leaves(inner, out),
        _ => {}
    }
}
/// CSS flex shorthand, projected into the three longhands before bytecode.
pub(crate) fn flex_component(value: &Expr, index: usize) -> Result<Expr, LowerError> {
    contract_syntax::flex::flex_component(value, index)
        .or_else(|span| err("lower-attr-value", contract_syntax::flex::FLEX_SYNTAX, span))
}
/// A literal `flex` (a number or the CSS shorthand's text) as its three
/// longhands; `None` for a computed one, which the bake's measured-layout
/// lint judges.
pub(crate) fn flex_longhands(value: &Expr) -> Option<(f64, f64, String)> {
    let value = style_input(value);
    if !matches!(value, Expr::Str(..)) && numeric_literal(value).is_none() {
        return None;
    }
    let part = |i| flex_component(value, i).ok();
    let grow = part(0).as_ref().and_then(numeric_literal)?;
    let shrink = part(1).as_ref().and_then(numeric_literal)?;
    let Some(Expr::Str(basis, _)) = part(2) else {
        return None;
    };
    Some((grow, shrink, basis))
}
/// Whether a literal flex basis is a definite length: not `auto`, a content
/// keyword or a zero percentage.
pub(crate) fn flex_basis_bounds(basis: &str) -> bool {
    let basis = basis.trim().to_ascii_lowercase();
    let intrinsic = matches!(
        basis.as_str(),
        "auto" | "content" | "min-content" | "max-content" | "fit-content"
    );
    let zero_percent = basis
        .strip_suffix('%')
        .is_some_and(|n| exact_num::css_f64(n.trim()) == Some(0.0));
    !(intrinsic || zero_percent)
}
/// Why a multi-column or break value is refused (LLP 1093 §1), if it is.
fn multicol_value(rows: &[StyleId], v: &str) -> Option<&'static str> {
    let has = |row| rows.contains(&row);
    if has(StyleId::ColumnRuleStyle)
        && matches!(
            v,
            "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset"
        )
    {
        return Some("the native hosts paint only `none`, `hidden` and `solid` column rules; Chrome would paint this one and they would not");
    }
    if (has(StyleId::BreakBefore) || has(StyleId::BreakAfter))
        && matches!(
            v,
            "page"
                | "left"
                | "right"
                | "recto"
                | "verso"
                | "always"
                | "all"
                | "region"
                | "avoid-page"
                | "avoid-region"
        )
    {
        return Some("is a page or region break, and exact3 fragments only into columns (pages and regions stay out); use `column`, `avoid-column`, `avoid` or `auto`");
    }
    if has(StyleId::BreakInside) && matches!(v, "avoid-page" | "avoid-region") {
        return Some("is a page or region value, and exact3 fragments only into columns; use `avoid-column`, `avoid` or `auto`");
    }
    if has(StyleId::ColumnFill) && v == "balance-all" {
        return Some("balances every fragment of paged media, which exact3 does not have; use `balance` or `auto`");
    }
    if has(StyleId::ColumnWidth) && v.ends_with('%') {
        return Some("CSS `column-width` is a length or `auto`, never a percentage; use `column-count` to divide the width");
    }
    None
}
#[cfg(test)]
mod tests;
