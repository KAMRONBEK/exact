//! What the components below a provider know of the platform.

use super::{Cow, Fact, Facts, Platform};
use crate::ast::{Component, File};
use crate::members::declared;
use std::collections::BTreeMap;

impl Platform<'_> {
    /// Each name that every component providing it gives the same fact, where `facts` are those of
    /// `all`. A store that is provided gives what its owner knows of each member.
    pub(super) fn provided(&self, all: &[(&File, &Component)], facts: &[Facts]) -> Facts {
        let mut provided = BTreeMap::<Cow<'_, str>, Option<Fact>>::new();
        let mut provide = |name, fact| {
            let all = provided.entry(name).or_insert(fact);
            *all = all.filter(|all| Some(*all) == fact);
        };
        for ((_, component), facts) in all.iter().zip(facts) {
            for binding in component.provider_bindings() {
                let Some((alias, store)) = crate::stores::whole(binding) else {
                    provide((&*binding.name).into(), self.fact(&binding.expr, facts));
                    continue;
                };
                // One binding for each member, as if it were written out.
                let store = all.iter().find(|(_, c)| c.name == store);
                for (member, ..) in store.into_iter().flat_map(|(_, c)| declared(c)) {
                    let fact = facts.get(&format!("{alias}.{member}")).copied();
                    let fact = fact.filter(|fact| !matches!(fact, Fact::Runtime(_)));
                    provide(format!("{}.{member}", binding.name).into(), fact);
                }
            }
        }
        let facts = provided.into_iter();
        facts
            .filter_map(|(name, fact)| Some((name.into_owned(), fact?)))
            .collect()
    }
}
