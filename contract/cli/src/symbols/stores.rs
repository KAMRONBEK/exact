//! The parameters of a store that a component owns. Its members are in that component, where the
//! argument stands in the place of each parameter.

use super::Resolver;
use contract_syntax::stores::parameter_uses;
use std::collections::BTreeSet;

impl Resolver<'_> {
    /// Define the parameters of each owned store, and refer each use in the store to its own.
    pub(super) fn store_parameters(&mut self) {
        let unowned: BTreeSet<_> = self.file.unowned_stores().map(|(at, _)| at).collect();
        let stores = self.file.stores().iter().enumerate();
        for (at, store) in stores.filter(|(at, _)| !unowned.contains(at)) {
            let types = self.types.stores.get(at).filter(|_| self.typed);
            let of = Some(store.name.as_str());
            for (i, p) in store.props.iter().enumerate() {
                let to = self.graph.define("prop", &p.name, p.span, of, None);
                let ty = types.and_then(|ct| ct.props.get(i));
                self.graph.definitions[to].ty = ty.and_then(|ty| self.typescript(ty, None));
            }
            let uses = parameter_uses(store);
            for (name, span) in &uses {
                self.refer("prop", name, *span, of, None);
            }
            (self.graph.parameters).extend(uses.into_iter().map(|(_, span)| span));
        }
    }

    /// Leave out what was found twice: an argument is read at its own place and in the store.
    pub(super) fn references_once(&mut self) {
        if !self.file.stores().is_empty() {
            let mut found = BTreeSet::new();
            (self.graph.references).retain(|r| found.insert((r.span, r.to)));
        }
    }
}
