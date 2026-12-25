//! A row that only `@media` sets keeps the value under it while the query is false: an
//! earlier row's, its class's, or the one the element has unwritten (a `column`'s direction).

use crate::anatomy::rows_of;
use contract_syntax::media::{over, unset};
use contract_syntax::state::state_of;
use contract_syntax::{Attr, Expr};
use exact_kernel_style::StyleId;

/// Fill the rows of `class` in place and return the element's `own` rows filled, or `None`
/// when no row needs a value.
pub(crate) fn fill(
    class: &mut Option<Vec<Attr>>,
    own: &[Attr],
    unwritten: &dyn Fn() -> Vec<(StyleId, Expr)>,
) -> Option<Vec<Attr>> {
    let mut all = class.iter().flatten().chain(own);
    if !all.any(|a| unset(&a.value)) {
        return None;
    }
    let unwritten = unwritten();
    let sheet = class.take();
    let mut rows = Vec::with_capacity(sheet.as_ref().map_or(0, Vec::len) + own.len());
    for row in sheet.iter().flatten() {
        push(&mut rows, row, &unwritten);
    }
    let mut start = rows.len();
    for row in own {
        // The filled row holds the class's value, so the class's own row goes.
        let under = rows[..start].iter().position(|a| a.name == row.name);
        push(&mut rows, row, &unwritten);
        if let Some(under) = under {
            rows.remove(under);
            start -= 1;
        }
    }
    let own = rows.split_off(start);
    *class = sheet.map(|_| rows);
    Some(own)
}

fn push(rows: &mut Vec<Attr>, row: &Attr, unwritten: &[(StyleId, Expr)]) {
    if !unset(&row.value) {
        return rows.push(row.clone());
    }
    let ids = rows_of(row);
    let same = rows.iter().any(|a| a.name == row.name);
    let split = !same && ids.len() > 1 && state_of(&row.name).is_none();
    let parts = split.then(|| crate::class::longhands(row)).flatten();
    for mut part in parts.unwrap_or_else(|| vec![row.clone()]) {
        if let Some(under) = under(rows, &part, unwritten) {
            over(&mut part.value, &under);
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
            let mut parts = crate::class::longhands(a)?.into_iter();
            return parts.find(|p| rows_of(p) == ids).map(|p| p.value);
        }
    }
    let mut values = unwritten.iter().rev();
    values
        .find(|(id, _)| single && *id == ids[0])
        .map(|(_, value)| value.clone())
}
