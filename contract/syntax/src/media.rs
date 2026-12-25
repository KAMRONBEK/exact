//! What a row that only `@media` sets falls back to: the value the element would have
//! without the query. The parser leaves that arm `none`.

use crate::ast::Expr;

/// The name `under` is bound to where a parameter of `value` could hide a name it reads.
const UNDER: &str = "@under";

fn reads_viewport(condition: &Expr) -> bool {
    matches!(condition, Expr::Binary(_, side, ..)
        if matches!(&**side, Expr::Member(of, ..)
            if matches!(&**of, Expr::Ident(name, _) if name == crate::EXACT_RM_RESOURCE)))
}

/// Whether `value` has no value while some media query is false.
pub fn unset(value: &Expr) -> bool {
    match value {
        Expr::Ternary(condition, yes, no, _) => {
            unset(yes) || unset(no) || (reads_viewport(condition) && matches!(**no, Expr::None(_)))
        }
        Expr::Let { body, .. } => unset(body),
        _ => false,
    }
}

/// Put `under` where a false media query leaves `value` unset. An author's own `none` stays.
pub fn over(value: &mut Expr, under: &Expr) {
    fn fill(value: &mut Expr, under: &Expr) {
        match value {
            Expr::Ternary(condition, yes, no, _) => {
                fill(yes, under);
                if reads_viewport(condition) && matches!(**no, Expr::None(_)) {
                    **no = under.clone();
                } else {
                    fill(no, under);
                }
            }
            Expr::Let { body, .. } => fill(body, under),
            _ => {}
        }
    }
    if !unset(value) {
        return;
    }
    let literal = matches!(under, Expr::Str(..) | Expr::Number(..) | Expr::None(_));
    if literal || !matches!(value, Expr::Let { .. }) {
        return fill(value, under);
    }
    let span = value.span();
    fill(value, &Expr::Ident(UNDER.into(), span));
    let body = std::mem::replace(value, Expr::None(span));
    *value = Expr::Let {
        name: UNDER.into(),
        value: Box::new(under.clone()),
        body: Box::new(body),
        span,
    };
}
