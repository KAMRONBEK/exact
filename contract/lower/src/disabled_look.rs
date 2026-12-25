//! @ref LLP 1115.000 D6 — a default yields to the author's version of the same state: a
//! disabled custom pressable dims, unless its author styles its own disabled state. Decided
//! here, once, from the element as written: Contract marks the node (`disabledStyled`), and
//! every host reads the mark before it dims one. A platform's own button keeps the platform's
//! disabled face; iOS also reads the mark there. A node styles its own
//! disabled state when it has `disabled` and - writes `opacity`, whatever its value: the
//! author said how faint it is; - or writes a colour, a background, a border (or its colour)
//! or a filter whose expression reads a name its `disabled` expression reads from outside it
//! (a slot, a derive, a prop; not a callback's parameter or a `match` binding): the look
//! changes with what disables it. A colour may also read what the derives in `disabled` are
//! derived from, or the reverse. Two derives that only share a source do not count: one can
//! say which row is selected and the other that the page is busy. A literal `disabled` reads
//! nothing, so only an `opacity` marks it.

use crate::Lowerer;
use contract_syntax::{Attr, Expr};
use contract_types::{Ref, Scope};
use std::collections::BTreeSet;

/// The paint a disabled look is drawn in.
const PAINT: &[&str] = &[
    "color",
    "background",
    "background-color",
    "background-image",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "filter",
];

impl Lowerer<'_> {
    /// Whether the element, as its classes expanded it, styles its own disabled state.
    pub(crate) fn styles_disabled(&self, attrs: &[Attr], scope: &Scope) -> bool {
        let Some(disabled) = attrs.iter().rev().find(|a| a.name == "disabled") else {
            return false;
        };
        if attrs.iter().any(|a| a.name == "opacity") {
            return true;
        }
        let (reads, all) = self.reads(&disabled.value, scope);
        let mut paints = attrs.iter().filter(|a| PAINT.contains(&a.name.as_str()));
        paints.any(|a| {
            let (paint, all_paint) = self.reads(&a.value, scope);
            !reads.is_disjoint(&all_paint) || !paint.is_disjoint(&all)
        })
    }

    /// The names `e` reads, and those with what its derives read in turn.
    fn reads(&self, e: &Expr, scope: &Scope) -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut seen, mut pending) = (BTreeSet::new(), Vec::new());
        free_reads(e, &mut Vec::new(), &mut pending);
        let direct = pending.iter().cloned().collect();
        while let Some(name) = pending.pop() {
            // A loop's or a match's name can hide a derive's.
            if let Some((Ref::Derive(i), _)) = scope.lookup(&name) {
                let derive = self.root.derives.get(i as usize);
                if let Some(d) = derive.filter(|d| d.name == name && !seen.contains(&name)) {
                    free_reads(&d.expr, &mut Vec::new(), &mut pending);
                }
            }
            seen.insert(name);
        }
        (direct, seen)
    }
}

/// The names an expression reads from outside it: not a callback's
/// parameters, a `match` arm's binding or a `let`'s name in its own scope
/// (`bound`); a call reads its arguments, not its name.
pub(crate) fn free_reads(e: &Expr, bound: &mut Vec<String>, out: &mut Vec<String>) {
    if let Expr::Ident(n, _) = e {
        if !bound.contains(n) {
            out.push(n.clone());
        }
    }
    for (x, binds) in e.scoped_operands() {
        let depth = bound.len();
        bound.extend(binds.iter().map(String::from));
        free_reads(x, bound, out);
        bound.truncate(depth);
    }
}
