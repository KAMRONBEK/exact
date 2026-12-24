//! The `flex` shorthand and its longhands (CSS Flexbox 1 §7.1.1).

use crate::{Expr, Span, TypeExpr};

/// The longhands that `flex` sets, in its own order.
pub const FLEX_LONGHANDS: [&str; 3] = ["flex-grow", "flex-shrink", "flex-basis"];

/// The refusal of a malformed `flex` literal.
pub const FLEX_SYNTAX: &str = "`flex` expects none, auto, or <grow> [<shrink>] [<basis>]";

/// Longhand `index` of a `flex` value, through its choices. The error is the span of a
/// malformed literal.
pub fn flex_component(value: &Expr, index: usize) -> Result<Expr, Span> {
    let mut value = value;
    // An enum argument constrains its call, not the longhand.
    while let Expr::Typed(inner, TypeExpr::Enum(..), _) = value {
        value = inner;
    }
    let mut out = value.clone();
    match &mut out {
        Expr::None(_) => {}
        Expr::Ternary(_, yes, no, _) => {
            **yes = flex_component(yes, index)?;
            **no = flex_component(no, index)?;
        }
        Expr::Match { some, none, .. } => {
            **some = flex_component(some, index)?;
            **none = flex_component(none, index)?;
        }
        Expr::Let { body, .. } => **body = flex_component(body, index)?,
        Expr::Str(text, span) => {
            let number = |s: &str| exact_num::css_f64(s).filter(|n| *n >= 0.0);
            let (grow, shrink, basis) = match text.trim() {
                word if word.eq_ignore_ascii_case("none") => (0.0, 0.0, "auto"),
                word if word.eq_ignore_ascii_case("auto") => (1.0, 1.0, "auto"),
                word if word.eq_ignore_ascii_case("initial")
                    || word.eq_ignore_ascii_case("unset") =>
                {
                    (0.0, 1.0, "auto")
                }
                text => {
                    let mut depth = 0;
                    let words: Vec<_> = text
                        .split(|c: char| {
                            if c == '(' {
                                depth += 1;
                            }
                            if c == ')' {
                                depth -= 1;
                            }
                            c.is_ascii_whitespace() && depth == 0
                        })
                        .filter(|s| !s.is_empty())
                        .collect();
                    let mut factors = Vec::new();
                    let mut factor_positions = Vec::new();
                    let mut basis = None;
                    for (position, word) in words.into_iter().enumerate() {
                        if let Some(n) = number(word) {
                            factors.push(n);
                            factor_positions.push(position);
                        } else if basis.replace(word).is_some() {
                            return Err(*span);
                        }
                    }
                    // A third unitless zero is a zero length, not a factor.
                    if factors.len() == 3 && factors[2] == 0.0 && basis.is_none() {
                        factors.pop();
                        factor_positions.pop();
                        basis = Some("0px");
                    }
                    if factors.len() > 2
                        || (factors.is_empty() && basis.is_none())
                        || depth != 0
                        || (factor_positions.len() == 2
                            && factor_positions[1] != factor_positions[0] + 1)
                    {
                        return Err(*span);
                    }
                    (
                        factors.first().copied().unwrap_or(1.0),
                        factors.get(1).copied().unwrap_or(1.0),
                        basis.unwrap_or("0%"),
                    )
                }
            };
            out = match index {
                0 => Expr::Number(grow, *span),
                1 => Expr::Number(shrink, *span),
                _ => Expr::Str(basis.into(), *span),
            };
        }
        _ if index == 1 => out = Expr::Number(1.0, value.span()),
        _ if index == 2 => out = Expr::Str("0%".into(), value.span()),
        _ => {}
    }
    Ok(out)
}
