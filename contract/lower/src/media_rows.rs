//! An absent option or unmatched media query leaves the earlier declaration,
//! the class or the element's own default in effect.

use crate::anatomy::rows_of;
use crate::LowerError;
use contract_syntax::media::{over, unset};
use contract_syntax::state::state_of;
use contract_syntax::{Attr, Expr};
use exact_kernel_style::StyleId;

/// The element's rows with each optional value as the choice of its payload or `none`, and the
/// names of the optional ones. Only those keep an earlier row of the same name, a style list's.
pub(crate) fn declarations<'e>(
    attrs: &'e [Attr],
    scope: &contract_types::Scope,
    shapes: &contract_types::Shapes,
    body: &dyn Fn(&str) -> Option<&'e Expr>,
) -> Result<(Option<Vec<Attr>>, Vec<String>), LowerError> {
    use contract_types::Ty;
    let mut prepared = None;
    let mut optional = Vec::new();
    for (i, attr) in attrs.iter().enumerate() {
        let literal = matches!(
            attr.value,
            Expr::Str(..) | Expr::Number(..) | Expr::Bool(..)
        );
        if literal || !crate::tags::style(&attr.name) || overridden(attrs, i) {
            continue;
        }
        let Ok(Ty::Option(inner)) = contract_types::infer(&attr.value, scope, shapes) else {
            continue;
        };
        if !matches!(*inner, Ty::Number | Ty::String | Ty::Enum(_) | Ty::Unknown) {
            continue;
        }
        let target = crate::tags::attr(&attr.name);
        let syntax = target.map(|target| crate::values::style_syntax(&target));
        if syntax == Some(crate::values::StyleSyntax::Sides) {
            crate::shorthands::computed_list(&attr.name, &attr.value, body)?;
        }
        if *inner == Ty::Number && rows_of(attr).contains(&StyleId::BoxShadow) {
            return Err(crate::values::shadow_text(attr, attr.span));
        }
        optional.push(attr.name.clone());
        prepared.get_or_insert_with(|| attrs.to_vec())[i].value = payload(attr.value.clone());
    }
    let dropped = |i: usize| {
        let name = &attrs[i].name;
        overridden(attrs, i) && crate::tags::style(name) && !optional.contains(name)
    };
    if (0..attrs.len()).any(&dropped) {
        let mut at = 0..;
        let rows = prepared.get_or_insert_with(|| attrs.to_vec());
        rows.retain(|_| !dropped(at.next().unwrap()));
    }
    Ok((prepared, optional))
}

/// Whether a later row has the name of row `i`.
fn overridden(rows: &[Attr], i: usize) -> bool {
    rows[i + 1..].iter().any(|a| a.name == rows[i].name)
}

/// Expose literal results to the usual row checks and the web's finite
/// choices. A computed option is evaluated once by the ordinary match.
fn payload(value: Expr) -> Expr {
    let span = value.span();
    match value {
        Expr::None(_) => value,
        Expr::Some(inner, _) if !inner.in_optional_chain() => *inner,
        Expr::Typed(inner, ..) => payload(*inner),
        Expr::Let {
            name, value, body, ..
        } => Expr::Let {
            name,
            value,
            body: Box::new(payload(*body)),
            span,
        },
        Expr::Ternary(c, yes, no, _) => {
            Expr::choice(c, payload(yes.into_inner()), payload(no.into_inner()), span)
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => Expr::Match {
            subject,
            var,
            some: contract_syntax::Part::new(payload(some.into_inner())),
            none: contract_syntax::Part::new(payload(none.into_inner())),
            span,
        },
        _ => Expr::Match {
            subject: contract_syntax::Part::new(value),
            var: "$style".into(),
            some: contract_syntax::Part::new(Expr::Ident("$style".into(), span)),
            none: contract_syntax::Part::new(Expr::None(span)),
            span,
        },
    }
}

/// Fill the rows of `class` in place and return the element's `own` rows filled, or `None`
/// when no row needs a value.
pub(crate) fn fill(
    class: &mut Option<Vec<Attr>>,
    own: &[Attr],
    unwritten: &dyn Fn() -> Vec<(StyleId, Expr)>,
    optional: &[String],
) -> Option<Vec<Attr>> {
    let mut all = class.iter().flatten().chain(own);
    if optional.is_empty() && !all.any(|a| unset(&a.value)) {
        return None;
    }
    let unwritten = unwritten();
    let sheet = class.take();
    let mut rows = Vec::with_capacity(sheet.as_ref().map_or(0, Vec::len) + own.len());
    for row in sheet.iter().flatten() {
        push(&mut rows, row, &unwritten, false);
    }
    let mut start = rows.len();
    for (i, row) in own.iter().enumerate() {
        // The filled row holds the earlier row's value, so the earlier row goes.
        let under = rows.iter().position(|a| a.name == row.name);
        let optional = optional.contains(&row.name) && !overridden(own, i);
        push(&mut rows, row, &unwritten, optional);
        if let Some(under) = under {
            rows.remove(under);
            start -= usize::from(under < start);
        }
    }
    let own = rows.split_off(start);
    *class = sheet.map(|_| rows);
    Some(own)
}

fn push(rows: &mut Vec<Attr>, row: &Attr, unwritten: &[(StyleId, Expr)], optional: bool) {
    if !optional && !unset(&row.value) {
        return rows.push(row.clone());
    }
    let ids = rows_of(row);
    let same = rows.iter().any(|a| a.name == row.name);
    let longhand = |a: &Attr| {
        a.name != row.name
            && state_of(&a.name).is_none()
            && rows_of(a).iter().any(|id| ids.contains(id))
    };
    let split =
        ids.len() > 1 && state_of(&row.name).is_none() && (!same || rows.iter().any(longhand));
    let parts = split
        .then(|| crate::class::longhands(row, optional))
        .flatten();
    let coloured = (rows.iter().chain([row])).any(crate::shorthands::colours_lines);
    for mut part in parts.unwrap_or_else(|| vec![row.clone()]) {
        if !coloured && rows_of(&part) == [StyleId::TextDecorationColor] {
            continue;
        }
        if let Some(under) = under(rows, &part, unwritten) {
            if optional {
                part.value = crate::states::over(part.value, &under);
            } else {
                over(&mut part.value, &under);
            }
            // No author's row may hold a metric the compiler writes.
            part.written &= !crate::states::metric_in(&part.value);
        }
        rows.push(part);
    }
}

/// The value `row` replaces: the last of `rows` to write it, alone or in a shorthand.
fn under(rows: &[Attr], row: &Attr, unwritten: &[(StyleId, Expr)]) -> Option<Expr> {
    let ids = rows_of(row);
    let single = ids.len() == 1 && state_of(&row.name).is_none();
    for a in rows.iter().rev() {
        if a.name == row.name {
            return Some(a.value.clone());
        }
        if single && state_of(&a.name).is_none() && rows_of(a).contains(&ids[0]) {
            let mut parts = crate::class::longhands(a, true)?.into_iter();
            return parts.find(|p| rows_of(p) == ids).map(|p| p.value);
        }
    }
    let mut values = unwritten.iter().rev();
    values
        .find(|(id, _)| single && *id == ids[0])
        .map(|(_, value)| value.clone())
}
