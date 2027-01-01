//! Style and glass-group attribute value inference helpers.

use crate::{arms, disagree, infer, Ref, Scope, Shapes, Ty, TypeError};
use contract_syntax::Expr;

/// `glassGroup`'s value: a number, the literal `"auto"` (typed as the number
/// it lowers to), or a choice between them, through a `let` a shared derive
/// makes. A number beside a string a component's prop forwards is unknown
/// here; lowering sees the value expanded, the forwarded `"auto"` a literal.
pub(super) fn glass_group_value(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    match e {
        Expr::Str(s, _) if s == "auto" => Ok(Ty::Number),
        Expr::Ternary(..) | Expr::Match { .. } => {
            let (ta, tb) = arms(e, scope, shapes, glass_group_value)?;
            let either = |a: &Ty, b: &Ty| {
                (a == &Ty::Number && b.is_string()) || (a.is_string() && b == &Ty::Number)
            };
            match ta.unify(&tb) {
                Some(t) => Ok(t),
                None if either(&ta, &tb) => Ok(Ty::Unknown),
                None => Err(disagree(e, &ta, &tb)),
            }
        }
        Expr::Let {
            name, value, body, ..
        } => {
            let t = if spacing_tree(value) {
                glass_group_value(value, scope, shapes)?
            } else {
                infer(value, scope, shapes)?
            };
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), t)]);
            glass_group_value(body, &inner, shapes)
        }
        _ => infer(e, scope, shapes),
    }
}

/// Whether a value is a spacing as written: `"auto"`, a number, or a choice
/// of them — so a `let` binding one is rewritten and one binding a condition
/// is not.
fn spacing_tree(e: &Expr) -> bool {
    match e {
        Expr::Str(s, _) => s == "auto",
        Expr::Number(..) => true,
        Expr::Unary(_, inner, _) => matches!(**inner, Expr::Number(..)),
        Expr::Ternary(_, a, b, _) => spacing_tree(a) && spacing_tree(b),
        Expr::Match { some, none, .. } => spacing_tree(some) && spacing_tree(none),
        _ => false,
    }
}

/// A style row is one CSS value space — a length or a keyword — so a style
/// attribute's ternary or `match` may put a number in one arm and a string
/// in the other; lowering checks each literal against the row and the
/// runner converts each value; `none` clears a row, as a one-sided class does.
/// Arms that disagree otherwise are refused as
/// any expression's are. A `let` around the choice (a shared derive's or
/// prop's) leaves its arms the value's.
pub fn style_value(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    let result = style_branches(e, scope, shapes)?;
    Ok(if result.mixed { Ty::Unknown } else { result.ty })
}

// Remember a concrete arm until every sibling has been checked. A mixed
// number and string still conflicts with a bool, even in a nested choice.
struct StyleBranches {
    ty: Ty,
    mixed: bool,
}

impl StyleBranches {
    fn one(ty: Ty) -> Self {
        Self { ty, mixed: false }
    }

    fn join(&mut self, e: &Expr, other: Self) -> Result<(), TypeError> {
        let dimension = |t: &Ty| t == &Ty::Number || t.is_string();
        match self.ty.unify(&other.ty) {
            Some(ty) => self.ty = ty,
            None if dimension(&self.ty) && dimension(&other.ty) => self.mixed = true,
            None => return Err(disagree(e, &self.ty, &other.ty)),
        }
        self.mixed |= other.mixed;
        Ok(())
    }
}

fn style_branches(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<StyleBranches, TypeError> {
    match e {
        Expr::None(_) => Ok(StyleBranches::one(Ty::Unknown)),
        Expr::Let {
            name, value, body, ..
        } => {
            let t = infer(value, scope, shapes)?;
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), t)]);
            style_branches(body, &inner, shapes)
        }
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => {
            let mut result = StyleBranches::one(Ty::Unknown);
            crate::match_arms::each_arm(
                subject,
                outcome.as_deref(),
                arms,
                *span,
                scope,
                shapes,
                |body, inner| result.join(e, style_branches(body, inner, shapes)?),
            )?;
            Ok(result)
        }
        Expr::Ternary(..) | Expr::Match { .. } => {
            let (mut a, b) = arms(e, scope, shapes, style_branches)?;
            a.join(e, b)?;
            Ok(a)
        }
        _ => infer(e, scope, shapes).map(StyleBranches::one),
    }
}
