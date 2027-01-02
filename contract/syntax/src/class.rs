//! A class chooses a style or no style. Only conditions read values, so
//! substituting a prop must leave a style with the same name alone.

pub use crate::platform_arms::eval_const_bool;
use crate::{Expr, Span};

/// Each style row can need one value per arm, including repeated styles.
pub const MAX_CLASS_LEAVES: usize = 16;

/// A malformed or oversized class choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassError {
    /// An arm must name a style or use `none`.
    Invalid(Span),
    /// The count includes every arm before folding.
    TooManyLeaves(usize, Span),
}

impl ClassError {
    /// Point to the invalid arm or to the whole choice if it exceeds the limit.
    pub fn span(self) -> Span {
        match self {
            Self::Invalid(span) | Self::TooManyLeaves(_, span) => span,
        }
    }

    /// The same repair applies during type checking, lowering and host admission.
    pub fn message(self) -> String {
        match self {
            Self::Invalid(_) => "Write a style name, `none`, or a choice such as `class=(cond ? A : other ? B : none)`. A style with parameters goes in `style`, as in `style=[Chip(active)]`".into(),
            Self::TooManyLeaves(count, _) => format!(
                "`class=` has {count} arms. Use at most {MAX_CLASS_LEAVES}, including `none`"
            ),
        }
    }
}

fn for_each_leaf<'a>(expr: &'a Expr, f: &mut impl FnMut(&'a Expr)) {
    if let Expr::Ternary(_, yes, no, _) = expr {
        for_each_leaf(yes, f);
        for_each_leaf(no, f);
    } else {
        f(expr);
    }
}

/// Validate the shape before resolving styles or folding conditions.
pub fn validate(expr: &Expr) -> Result<(), ClassError> {
    let mut count = 0;
    let mut invalid = None;
    for_each_leaf(expr, &mut |leaf| {
        count += 1;
        if !matches!(leaf, Expr::Ident(..) | Expr::None(_)) {
            invalid.get_or_insert(ClassError::Invalid(leaf.span()));
        }
    });
    if let Some(error) = invalid {
        return Err(error);
    }
    if count > MAX_CLASS_LEAVES {
        return Err(ClassError::TooManyLeaves(count, expr.span()));
    }
    Ok(())
}

/// Each distinct alternative in source order. Keep an empty alternative
/// so a check of the complete set of rows also sees the unstyled node.
pub fn alternatives(expr: &Expr) -> Result<Vec<Option<&str>>, ClassError> {
    validate(expr)?;
    let mut names = Vec::new();
    for_each_leaf(expr, &mut |leaf| {
        let name = match leaf {
            Expr::Ident(name, _) => Some(name.as_str()),
            _ => None,
        };
        if !names.contains(&name) {
            names.push(name);
        }
    });
    Ok(names)
}

/// Include repeated references and skip malformed arms during editing.
pub fn style_names(expr: &Expr) -> Vec<(&str, Span)> {
    let mut names = Vec::new();
    for_each_leaf(expr, &mut |leaf| {
        if let Expr::Ident(name, span) = leaf {
            names.push((name.as_str(), *span));
        }
    });
    names
}

/// Visit every condition expression in a `class=` ternary tree in source order.
pub fn for_each_cond<'a>(expr: &'a Expr, f: &mut impl FnMut(&'a Expr)) {
    if let Expr::Ternary(cond, yes, no, _) = expr {
        f(cond);
        for_each_cond(yes, f);
        for_each_cond(no, f);
    }
}

/// Map every condition in a `class=` ternary tree while preserving style and
/// `none` leaves unchanged.
pub fn map_conds(expr: &Expr, f: &mut impl FnMut(&Expr) -> Expr) -> Expr {
    match expr {
        Expr::Ternary(cond, yes, no, span) => {
            Expr::choice(f(cond), map_conds(yes, f), map_conds(no, f), *span)
        }
        other => other.clone(),
    }
}

/// Fold any ternary in `expr` whose condition is a pure constant boolean.
pub fn fold_expr(expr: &Expr) -> Expr {
    match expr {
        Expr::Ternary(cond, yes, no, span) => {
            if let Some(b) = eval_const_bool(cond) {
                fold_expr(if b { yes } else { no })
            } else {
                Expr::choice(cond.clone(), fold_expr(yes), fold_expr(no), *span)
            }
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BinOp;

    fn sp() -> Span {
        Span::point(1, 1)
    }

    #[test]
    fn const_bool_folds_literals_and_leaves_runtime_alone() {
        let eq = Expr::Binary(
            BinOp::Eq,
            Box::new(Expr::Str("ghost".into(), sp())),
            Box::new(Expr::Str("ghost".into(), sp())),
            sp(),
        );
        assert_eq!(eval_const_bool(&eq), Some(true));

        let ne = Expr::Binary(
            BinOp::Eq,
            Box::new(Expr::Str("primary".into(), sp())),
            Box::new(Expr::Str("ghost".into(), sp())),
            sp(),
        );
        assert_eq!(eval_const_bool(&ne), Some(false));

        let runtime = Expr::Binary(
            BinOp::Eq,
            Box::new(Expr::Ident("variant".into(), sp())),
            Box::new(Expr::Str("ghost".into(), sp())),
            sp(),
        );
        assert_eq!(eval_const_bool(&runtime), None);

        // Short-circuiting `&&` and `||`.
        let short_and = Expr::Binary(
            BinOp::And,
            Box::new(ne.clone()),
            Box::new(runtime.clone()),
            sp(),
        );
        assert_eq!(eval_const_bool(&short_and), Some(false));
        let short_or = Expr::Binary(BinOp::Or, Box::new(eq.clone()), Box::new(runtime), sp());
        assert_eq!(eval_const_bool(&short_or), Some(true));
    }
}
