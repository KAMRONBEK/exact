//! `transform` on a box (LLP 1055.000 D5). A box takes CSS's 2D function list
//! (`matrix`, `translate`, `translateX/Y`, `scale`, `scaleX/Y`, `rotate`,
//! `skew`, `skewX/Y`, or `none`), at most 32 functions, as a literal or literal
//! choice, composed after `translate`, `rotate` and `scale` (CSS Transforms 2
//! §6.1). While the row rewrite remains, a `transform` alone expressible as
//! `translate`, `rotate` and `scale` in that order still lowers to those rows,
//! byte for byte as before; anything else valid in box CSS grammar (and any
//! valid list beside one of those rows) stays as the `transform` row.

use crate::LowerError;
use contract_syntax::{Attr, Expr, Span};
use exact_kernel::style::parse_css_number;
use exact_kernel::svg::transform::strip_unit;
use exact_kernel::{StyleId, StyleValue};

const ROWS: [&str; 3] = ["translate", "rotate", "scale"];

/// Whether `tag` is an SVG element whose `transform` uses SVG's grammar.
pub(crate) fn is_svg(tag: &str, in_svg: bool) -> bool {
    crate::svg::is_element(tag) || tag == "svg" || (tag == "text" && in_svg)
}

fn trim_css(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace())
}

/// Individual rows `transform` rewrites to when alone on a box, or `None` when
/// it stays on the `transform` row.
pub(crate) fn rewrite_rows(attrs: &[Attr], transform: &Attr) -> Option<Vec<Attr>> {
    if attrs.iter().any(|a| ROWS.contains(&a.name.as_str())) {
        return None;
    }
    Some(
        ROWS.into_iter()
            .zip(split(&transform.value).ok()?)
            .filter(|(_, value)| !matches!(value, Expr::None(_)))
            .map(|(name, value)| Attr {
                name: name.into(),
                value,
                span: transform.span,
                written: transform.written,
            })
            .collect(),
    )
}

/// Whether `a` (`transform` on a box) lowers to individual rows rather than
/// emitting `StyleId::Transform`, so `style-undrawn` skips rewritten boxes.
pub(crate) fn lowers_to_rows<'a>(
    tag: &str,
    mut all: impl Iterator<Item = &'a Attr>,
    a: &Attr,
) -> bool {
    a.name == "transform"
        && !crate::native::leftover(tag, a)
        && !all.any(|x| ROWS.contains(&x.name.as_str()))
        && split(&a.value).is_ok()
}

/// Rewrite a box's `transform` to individual rows when expressible alone, or
/// validate and normalize it as a box-grammar 2D list on `StyleId::Transform`.
pub(crate) fn lower(
    tag: &str,
    in_svg: bool,
    attrs: &[Attr],
) -> Result<Option<Vec<Attr>>, LowerError> {
    if is_svg(tag, in_svg) {
        return Ok(None);
    }
    let Some(index) = attrs
        .iter()
        .position(|a| a.name == "transform" && !crate::native::leftover(tag, a))
    else {
        return Ok(None);
    };
    let transform = &attrs[index];
    if let Some(rows) = rewrite_rows(attrs, transform) {
        let mut out = attrs.to_vec();
        out.remove(index);
        for row in rows {
            out.insert(index, row);
        }
        return Ok(Some(out));
    }
    Ok(
        normalize_box(&transform.value, transform.span)?.map(|value| {
            let mut out = attrs.to_vec();
            out[index].value = value;
            out
        }),
    )
}

fn zip3(
    [a0, a1, a2]: [Expr; 3],
    [b0, b1, b2]: [Expr; 3],
    span: Span,
    f: impl Fn(Box<Expr>, Box<Expr>) -> Expr,
) -> [Expr; 3] {
    [
        choice(a0, b0, span, &f),
        choice(a1, b1, span, &f),
        choice(a2, b2, span, &f),
    ]
}

fn split(value: &Expr) -> Result<[Expr; 3], ()> {
    match value {
        Expr::Str(text, span) => literal(text, *span),
        Expr::None(span) => Ok([Expr::None(*span), Expr::None(*span), Expr::None(*span)]),
        Expr::Ternary(cond, yes, no, span) => Ok(zip3(split(yes)?, split(no)?, *span, |a, b| {
            Expr::Ternary(cond.clone(), a, b, *span)
        })),
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => Ok(zip3(split(some)?, split(none)?, *span, |some, none| {
            Expr::Match {
                subject: subject.clone(),
                var: var.clone(),
                some,
                none,
                span: *span,
            }
        })),
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Ok(split(body)?.map(|row| match row {
            Expr::None(_) => row,
            body => Expr::Let {
                name: name.clone(),
                value: value.clone(),
                body: Box::new(body),
                span: *span,
            },
        })),
        // A literal given to an inline `enum<…>` prop, which expansion ascribes.
        Expr::Typed(inner, ..) => split(inner),
        _ => Err(()),
    }
}

fn choice(a: Expr, b: Expr, span: Span, build: impl FnOnce(Box<Expr>, Box<Expr>) -> Expr) -> Expr {
    match (&a, &b) {
        (Expr::None(_), Expr::None(_)) => Expr::None(span),
        (Expr::Str(x, _), Expr::Str(y, _)) if x == y => a,
        (Expr::Number(x, _), Expr::Number(y, _)) if x == y => a,
        _ => build(Box::new(a), Box::new(b)),
    }
}

fn literal(text: &str, span: Span) -> Result<[Expr; 3], ()> {
    let mut rows = [Expr::None(span), Expr::None(span), Expr::None(span)];
    let mut rest = text.trim();
    if rest.is_empty() || rest.eq_ignore_ascii_case("none") {
        return Ok(rows);
    }
    let mut last: Option<usize> = None;
    while !rest.is_empty() {
        let open = rest.find('(').ok_or(())?;
        let close = closing(rest, open).ok_or(())?;
        let args: Vec<&str> = arguments_with(&rest[open + 1..close], str::trim)
            .into_iter()
            .filter(|a| !a.is_empty())
            .collect();
        let (index, value) = function(rest[..open].trim(), &args, span)?;
        if last.is_some_and(|l| l >= index) {
            return Err(());
        }
        last = Some(index);
        rows[index] = value;
        rest = rest[close + 1..].trim_start();
    }
    Ok(rows)
}

fn closing(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 1 => return Some(open + i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn arguments_with(text: &str, trim: fn(&str) -> &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(trim(&text[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(trim(&text[start..]));
    out
}

fn row_accepts(rows: &[StyleId], v: StyleValue<'_>) -> bool {
    let mut probe = exact_kernel::StyleProps::default();
    rows.iter()
        .all(|&row| v.unsets(row) || probe.set_dynamic(row, &v).is_ok())
}

fn function(name: &str, args: &[&str], span: Span) -> Result<(usize, Expr), ()> {
    const TX: &[StyleId] = &[
        StyleId::Translate,
        StyleId::TranslatePercent,
        StyleId::TranslateZ,
    ];
    const ROT: &[StyleId] = &[StyleId::Rotate, StyleId::RotateAxis];
    let tx = |s: &str| {
        let v = s
            .strip_suffix('%')
            .and_then(|p| p.parse().ok())
            .map_or_else(|| StyleValue::Text(s.into()), StyleValue::Percent);
        row_accepts(TX, v)
    };
    let factor = |a: &str| -> Result<f64, ()> {
        let (n, k) = a.strip_suffix('%').map_or((a, 1.0), |n| (n, 0.01));
        exact_num::parse_f64(n)
            .ok()
            .filter(|n| n.is_finite())
            .map(|n| n * k)
            .ok_or(())
    };
    Ok(match (name.to_ascii_lowercase().as_str(), args) {
        ("translate" | "translatex", [x]) if tx(x) => (0, Expr::Str((*x).into(), span)),
        ("translate", [x, y]) if tx(&format!("{x} {y}")) => {
            (0, Expr::Str(format!("{x} {y}"), span))
        }
        ("translatey", [y]) if tx(&format!("0 {y}")) => (0, Expr::Str(format!("0 {y}"), span)),
        ("rotate" | "rotatez", [a]) if row_accepts(ROT, StyleValue::Text((*a).into())) => {
            (1, Expr::Str((*a).into(), span))
        }
        ("scale", [n]) => (2, Expr::Number(factor(n)?, span)),
        ("scale", [x, y]) => (2, Expr::Str(format!("{} {}", factor(x)?, factor(y)?), span)),
        ("scalex", [x]) => (2, Expr::Str(format!("{} 1", factor(x)?), span)),
        ("scaley", [y]) => (2, Expr::Str(format!("1 {}", factor(y)?), span)),
        _ => return Err(()),
    })
}

/// Validate a box's `transform` expression against CSS's 2D box grammar
/// (LLP 1055.000 D5), normalizing absolute lengths, non-`deg` angles,
/// percentage scale factors, and `none`.
pub(crate) fn normalize_box(value: &Expr, span: Span) -> Result<Option<Expr>, LowerError> {
    let mut out = value.clone();
    normalize_expr(&mut out)
        .map(|changed| changed.then_some(out))
        .map_err(|clause| LowerError {
            id: "lower-attr-tag",
            message: format!("{}; here {clause}", crate::vocab::BOX_TRANSFORM_REFUSAL),
            span,
        })
}

fn normalize_expr(value: &mut Expr) -> Result<bool, String> {
    match value {
        Expr::Str(text, _) => Ok(validate_literal(text)?.is_some_and(|n| {
            *text = n;
            true
        })),
        Expr::None(_) => Ok(false),
        Expr::Ternary(_, a, b, _) | Expr::Match { some: a, none: b, .. } => {
            Ok(normalize_expr(a)? | normalize_expr(b)?)
        }
        Expr::Let { body, .. } | Expr::Typed(body, _, _) => normalize_expr(body),
        _ => Err("the value is a bound string the compiler cannot read; write a literal `transform` or bind `translate`, `rotate` or `scale` instead".into()),
    }
}

fn validate_literal(text: &str) -> Result<Option<String>, String> {
    let t = trim_css(text);
    if t.eq_ignore_ascii_case("none") {
        return Ok((text != "none").then(|| "none".into()));
    }
    if t.is_empty() {
        return Err(
            "an empty string is not a CSS `transform`; write `none` or a 2D transform function"
                .into(),
        );
    }
    let (mut rest, mut parts, mut changed) = (t, Vec::new(), false);
    while !rest.is_empty() {
        if rest.starts_with(',') {
            return Err("a comma separates functions (SVG's grammar); in CSS separate transform functions with spaces".into());
        }
        let open = rest
            .find('(')
            .ok_or_else(|| format!("`{rest}` is not a transform function"))?;
        let name = &rest[..open];
        if name.ends_with(|c: char| c.is_ascii_whitespace()) {
            let trimmed = trim_css(name);
            return Err(format!("`{trimmed} (…)` has whitespace before `(`; in CSS write `{trimmed}(…)` with no space"));
        }
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(format!("`{name}(…)` is not a transform function"));
        }
        let close =
            closing(rest, open).ok_or_else(|| format!("`{name}(` has no closing parenthesis"))?;
        if parts.len() >= exact_kernel::svg::TransformList::MAX {
            return Err(format!("the list has more than {} transform functions; fold static steps into fewer functions or a `matrix(…)`", exact_kernel::svg::TransformList::MAX));
        }
        let norm = validate_function(name, &rest[open + 1..close])?;
        changed |= norm.is_some();
        parts.push(norm.unwrap_or_else(|| rest[..=close].to_string()));
        rest = rest[close + 1..].trim_start_matches(|c: char| c.is_ascii_whitespace());
    }
    let normalized = changed.then(|| parts.join(" "));
    let parsed = exact_kernel::svg::TransformList::parse(normalized.as_deref().unwrap_or(t))
        .ok_or_else(|| format!("`{t}` is not a valid 2D CSS transform list"))?;
    parsed
        .is_finite()
        .then_some(normalized)
        .ok_or_else(|| "the list's composed matrix is not finite".into())
}

const ANGLES: &[(&str, f64)] = &[
    ("deg", 1.0),
    ("grad", 0.9),
    ("rad", 180.0 / std::f64::consts::PI),
    ("turn", 360.0),
];

fn validate_function(name: &str, inner: &str) -> Result<Option<String>, String> {
    let lower = name.to_ascii_lowercase();
    let d3 = |h| Err(format!("`{name}(…)` is a 3D function; {h}"));
    let (min, max, kind, tag) = match lower.as_str() {
        "perspective" => return d3("use the `perspective` row on the parent box (LLP 1077 D8)"),
        "translatez" | "translate3d" => {
            return d3("use the `translate` row for a z offset (LLP 1077 D8)")
        }
        "rotatex" | "rotatey" | "rotate3d" => {
            return d3(
                "use the `rotate` row with an axis such as `rotate=\"45deg x\"` (LLP 1077 D8)",
            )
        }
        "rotatez" => return d3("write 2D `rotate(…)` or the `rotate` row"),
        "scalez" | "scale3d" | "matrix3d" => {
            return d3("a box's `transform` is 2D (LLP 1055.000 D5, LLP 1077 D8)")
        }
        "matrix" => (6, 6, "number", 0u8),
        "translate" | "translatex" | "translatey" => {
            (1, 1 + usize::from(lower == "translate"), "length", 2)
        }
        "scale" | "scalex" | "scaley" => (
            1,
            1 + usize::from(lower == "scale"),
            "number or percentage",
            1,
        ),
        "skew" | "skewx" | "skewy" | "rotate" => (1, 1 + usize::from(lower == "skew"), "angle", 3),
        _ => return Err(format!("`{name}(…)` is not a 2D CSS transform function")),
    };
    let args = arguments_with(inner, trim_css);
    if lower == "rotate"
        && (args.len() == 3 || (args.len() == 1 && args[0].split_ascii_whitespace().count() == 3))
    {
        return Err("three-argument `rotate(a cx cy)` is SVG's grammar; on a box write `rotate(a)` and set `transform-origin`".into());
    }
    if args.iter().any(|a| a.is_empty()) {
        return Err(format!("`{name}({inner})` has an empty argument"));
    }
    if args
        .iter()
        .any(|a| !a.contains('(') && a.contains(|c: char| c.is_ascii_whitespace()))
    {
        return Err(format!("`{name}({inner})` separates arguments with spaces (SVG's grammar); on a box separate CSS arguments with commas"));
    }
    if !(min..=max).contains(&args.len()) {
        let n = match (min, max) {
            (6, 6) => "six",
            (1, 2) => "one or two",
            _ => "one",
        };
        return Err(format!(
            "`{name}(…)` takes {n} {kind}{}",
            if max > 1 { "s" } else { "" }
        ));
    }
    let (mut out, mut changed) = (Vec::with_capacity(args.len()), false);
    for &a in &args {
        let norm = box_arg(tag, name, a)?;
        changed |= norm.is_some();
        out.push(norm.unwrap_or_else(|| a.to_string()));
    }
    Ok(changed.then(|| format!("{name}({})", out.join(", "))))
}

fn box_arg(tag: u8, name: &str, arg: &str) -> Result<Option<String>, String> {
    let f32_num = |s: &str| parse_css_number(s).filter(|v| (*v as f32).is_finite());
    match tag {
        0 => f32_num(arg)
            .map(|_| None)
            .ok_or_else(|| format!("`matrix(…)` argument `{arg}` is not a finite number")),
        1 => {
            let (n, pct) = arg.strip_suffix('%').map_or((arg, false), |n| (n, true));
            let r = f32_num(n)
                .map(|v| if pct { v / 100.0 } else { v })
                .filter(|v| (*v as f32).is_finite())
                .ok_or_else(|| format!("`{name}({arg})` is not a finite number or percentage"))?;
            Ok(pct.then(|| exact_num::Shortest(r).to_string()))
        }
        _ => {
            let is_len = tag == 2;
            if is_len && arg.contains('%') {
                return Err(format!("`{name}({arg})` uses a percentage; a box's `transform` takes absolute lengths only, so use the `translate` row instead"));
            }
            if is_len && arg.contains('(') {
                return Err(format!("`{name}({arg})` uses a CSS function; a box's `transform` takes absolute lengths only, so write a length or use the `translate` row"));
            }
            let canon = if is_len { "px" } else { "deg" };
            let matched = if is_len {
                exact_kernel::svg::Length::ABSOLUTE_UNITS
                    .iter()
                    .chain(&[("q", 96.0 / 101.6)])
                    .filter(|(u, _)| !u.is_empty())
                    .find_map(|&(u, s)| strip_unit(arg, u).map(|n| (u, n, f64::from(s))))
            } else {
                ANGLES
                    .iter()
                    .find_map(|&(u, s)| strip_unit(arg, u).map(|n| (u, n, s)))
            };
            if let Some((u, n, s)) = matched {
                let v = f32_num(n)
                    .map(|v| v * s)
                    .filter(|v| (*v as f32).is_finite())
                    .ok_or_else(|| format!("`{name}({arg})` is not a valid `{u}` value"))?;
                let fmt = if is_len { f64::from(v as f32) } else { v };
                return Ok((u != canon).then(|| format!("{}{canon}", exact_num::Shortest(fmt))));
            }
            if parse_css_number(arg).is_some() {
                let zero = arg
                    .split(['e', 'E'])
                    .next()
                    .is_some_and(|m| !m.bytes().any(|b| b.is_ascii_digit() && b != b'0'));
                return zero.then_some(None).ok_or_else(|| match is_len {
                    true => format!("`{name}({arg})` has a unitless non-zero length (SVG's grammar); on a box write `{arg}px`"),
                    false => format!("`{name}({arg})` has a unitless non-zero angle (SVG's grammar); on a box write a unit such as `{arg}deg`"),
                });
            }
            Err(match is_len {
                true => format!("`{name}({arg})` is not a CSS absolute length (or `0`); write pixels such as `10px`"),
                false => format!("`{name}({arg})` is not a CSS angle; write an angle in `deg`, `rad`, `grad` or `turn` (or `0`)"),
            })
        }
    }
}
