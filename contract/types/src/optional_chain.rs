//! `x?.field` (LLP 1218.000 D2): the parser writes `match x { case some(v) =>
//! some(v.field), case none => none }` without knowing the field's type. A
//! field that is already an option is the read's result as it stands, and the
//! next `?.` reads through it, so `a?.b?.c` is one option however many of its
//! fields are.

use super::{err_for_type, held, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Expr, Span};
use std::collections::BTreeSet;

/// The fields `?.` names that are declared options, by their spans. What
/// writes the expression out again without types (the Lean embedding,
/// `contract lean`) asks [`Shapes::reads_option`]; lowering decides by the
/// type it compiles.
#[derive(Debug, Default)]
pub(crate) struct OptionalReads(BTreeSet<Span>);

impl Shapes {
    /// Whether the field `?.` names at `span` is declared an option.
    pub fn optional_field(&self, span: Span) -> bool {
        self.optional_reads
            .lock()
            .is_ok_and(|reads| reads.0.contains(&span))
    }

    /// Whether `e` is a field `?.` reads, and it or one read before it is an
    /// option: its value is then an option already.
    pub fn reads_option(&self, mut e: &Expr) -> bool {
        if !e.in_optional_chain() {
            return false;
        }
        while let Expr::Member(obj, _, span) = e {
            if self.optional_field(*span) {
                return true;
            }
            e = obj;
        }
        false
    }
}

/// `some(value)`'s type: an option of `value`'s, or that type itself where
/// `?.` read an option.
pub(crate) fn some(value: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    let t = infer(value, scope, shapes)?;
    if matches!(t, Ty::Option(_)) && value.in_optional_chain() {
        return Ok(t);
    }
    held::value(&t, value, "`some(…)`")?;
    Ok(Ty::Option(Box::new(t)))
}

/// Whether `value` is an option that `?.` read, which `some(value)` keeps.
pub(crate) fn is_option(value: &Expr, scope: &Scope, shapes: &Shapes) -> bool {
    value.in_optional_chain() && matches!(infer(value, scope, shapes), Ok(Ty::Option(_)))
}

/// The type of `field`, which `?.` reads at `span` from a value of type `of`.
pub(crate) fn field(of: &Ty, field: &str, span: Span, shapes: &Shapes) -> Result<Ty, TypeError> {
    let (held, optional) = match of {
        Ty::Option(held) => (&**held, true),
        held => (held, false),
    };
    let Ty::Record(shape) = held else {
        return err_for_type(
            held,
            "type-not-a-record",
            format!(
                "`?.` reads a record's field, and `{held}` has none{}",
                contract_syntax::idioms::optional_call_fix(field)
            ),
            span,
        );
    };
    let Some((_, ty)) = shapes.field(shape, field) else {
        return Err(shapes.unknown_field(shape, field, span));
    };
    let declared = matches!(ty, Ty::Option(_));
    if declared {
        if let Ok(mut reads) = shapes.optional_reads.lock() {
            reads.0.insert(span);
        }
    }
    Ok(match optional && !declared {
        true => Ty::Option(Box::new(ty.clone())),
        false => ty.clone(),
    })
}
