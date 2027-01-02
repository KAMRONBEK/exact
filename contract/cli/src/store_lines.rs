//! Where each store enters the app, for the errors that stand in its declaration. Whether a member
//! can stand in a component is often found in a later pass, at the member itself, while the line
//! to move is the `store` line of the component (LLP 1035.005.004 D1).

use crate::{CompileError, RelatedLocation};
use contract_syntax::{Component, File, Span, VisitSpans};
use std::collections::{BTreeMap, BTreeSet};

struct Line {
    span: Span,
    written: String,
    owner: String,
}

/// The source and the line of a place. Two declarations never share one, and the default of a
/// parameter and a `where`, which stand outside the declaration's tree, are on a line that does.
fn line_of(span: Span) -> (u32, u32) {
    (span.source_id, span.line)
}

/// The lines of text of each store, and the `store` lines of the components that own it, also
/// through another store.
#[derive(Default)]
pub(crate) struct StoreLines(Vec<(BTreeSet<(u32, u32)>, Vec<Line>)>);

impl StoreLines {
    pub(crate) fn of(file: &File) -> StoreLines {
        // Walk the written lines before lifting can fail. Text-only compilation
        // supplies the same declarations after lifting, with qualified copies.
        let declarations = file.components.iter().filter(|c| c.stores.declared);
        let all: BTreeMap<_, _> = declarations
            .chain(file.stores())
            .map(|c| (c.name.as_str(), c))
            .collect();
        if all.is_empty() {
            return Self::default();
        }
        let mut owners = BTreeMap::<_, Vec<Line>>::new();
        for c in file.components.iter().filter(|c| !c.stores.declared) {
            for used in c.stores.lines().filter(|u| !u.alias.contains('.')) {
                let Some(store) = all.get(used.store.as_str()) else {
                    continue;
                };
                let mut pending = vec![*store];
                let mut seen = BTreeSet::new();
                while let Some(inner) = pending.pop() {
                    if !seen.insert(&inner.name) {
                        continue;
                    }
                    owners.entry(&inner.name).or_default().push(Line {
                        span: used.span,
                        written: format!("`store {} = {}(…)`", used.alias, store.declared_name()),
                        owner: c.declared_name().to_owned(),
                    });
                    pending.extend(
                        inner
                            .stores
                            .lines()
                            .filter_map(|u| all.get(u.store.as_str()).copied()),
                    );
                }
            }
        }
        let stores = owners.into_iter().map(|(name, lines)| {
            let mut places = BTreeSet::new();
            Component::clone(all[name.as_str()]).visit_spans(&mut |span| {
                places.insert(line_of(*span));
            });
            (places, lines)
        });
        StoreLines(stores.collect())
    }

    /// Add the lines to an error in a store, unless its message names one: a pass that knows
    /// which of them it refuses says so.
    pub(crate) fn add_to(&self, error: &mut CompileError) {
        let at = line_of(error.span);
        let stores = self.0.iter().filter(|(lines, _)| lines.contains(&at));
        let lines: Vec<&Line> = stores.flat_map(|(_, lines)| lines).collect();
        if error.is_warning() || lines.iter().any(|l| error.message.contains(&l.written)) {
            return;
        }
        let mut related = std::mem::take(&mut error.related).into_vec();
        for line in lines {
            if related.iter().all(|r| r.span != line.span) {
                related.push(RelatedLocation {
                    span: line.span,
                    file: None,
                    note: format!("{} puts this store into `{}`", line.written, line.owner),
                });
            }
        }
        error.related = related.into();
    }
}
