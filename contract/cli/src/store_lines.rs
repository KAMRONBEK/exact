//! Where each store enters the app, for the errors that stand in its declaration. Whether a member
//! can stand in a component is often found in a later pass, at the member itself, while the line
//! to move is the `store` line of the component (LLP 1035.005.004 D1).

use crate::{CompileError, RelatedLocation};
use contract_syntax::{Component, File, Span, VisitSpans};
use std::collections::BTreeSet;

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
        // The loader asks before the stores are taken out of the components.
        let (among, components): (Vec<_>, Vec<_>) =
            (file.components.iter()).partition(|c| c.stores.declared);
        let all: Vec<_> = among.into_iter().chain(file.stores()).collect();
        let stores = all.iter().map(|store| {
            let mut places = BTreeSet::new();
            Component::clone(store).visit_spans(&mut |span| {
                places.insert(line_of(*span));
            });
            let lines = components.iter().flat_map(|c| {
                let copies = c.stores.lifted.iter();
                let copies = copies.filter(|used| used.store == store.name);
                // A store inside another has the alias `outer.inner`.
                let lines = copies.filter_map(|used| {
                    let alias = used.alias.split('.').next()?;
                    c.stores.written().find(|line| line.alias == alias)
                });
                lines.map(|used| {
                    let named = all.iter().find(|store| store.name == used.store);
                    let store = named.map_or(&*used.store, |store| store.declared_name());
                    Line {
                        span: used.span,
                        written: format!("`store {} = {store}(…)`", used.alias),
                        owner: c.declared_name().to_owned(),
                    }
                })
            });
            (places, lines.collect())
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
