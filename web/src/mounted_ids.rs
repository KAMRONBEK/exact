//! Check the IDs that appear together in the published document.
use super::*;

pub(super) struct Declaration {
    count: usize,
    first: SsrViewId,
    last: SsrViewId,
    id: PropId,
}

impl Declaration {
    fn new(first: SsrViewId, id: PropId) -> Self {
        Self {
            count: 0,
            first,
            last: first,
            id,
        }
    }

    fn add(&mut self, view: SsrViewId) {
        self.count += 1;
        self.last = view;
    }

    fn duplicate(
        &self,
        plan: &Plan,
        runner: &DevStyleSnapshot,
        name: &str,
    ) -> exact_diag::Diagnostic {
        use crate::diagnostic::{refusal, STATIC};
        use exact_core_engine::style_snapshot::SsrOccurrence;
        let fix = "Give each target a distinct id";
        let message = format!(
            "id {name:?} matches {} elements; give each target a distinct id",
            self.count
        );
        let mut diagnostic = refusal(STATIC, message, fix);
        let Some((map, app)) = plan.places else {
            return diagnostic;
        };
        let places = |view| {
            let site = runner.view_site(view)?.0 as usize;
            let mut calls = Vec::new();
            let mut row = None;
            let mut steps: Vec<_> = runner.view_occurrences(view).rev().collect();
            while let Some(step) = steps.pop() {
                match step {
                    SsrOccurrence::Component(id) => {
                        let (file, (start, _)) = map.component_use(id)?;
                        calls.push((file, start));
                    }
                    SsrOccurrence::Row(_, value, _) => row = Some(value),
                    SsrOccurrence::Fill(_, shown) => steps.extend(shown.into_iter().rev()),
                }
            }
            if map.node_component(site).is_none() {
                let mut inline: Vec<_> = map.node_calls(runner.plan(), site).collect();
                inline.reverse();
                calls.extend(inline);
            }
            let mut ranges: Vec<_> = calls
                .into_iter()
                .filter_map(|call| crate::provenance::span(map, call, app).ok())
                .collect();
            ranges.extend(crate::provenance::range(map, site, app).ok());
            Some((ranges, row))
        };
        let (Some((first, first_row)), Some((last, last_row))) =
            (places(self.first), places(self.last))
        else {
            return diagnostic;
        };
        if let Some((a, b)) = first.iter().zip(&last).find(|(a, b)| a != b) {
            diagnostic.range = Some(a.clone());
            return diagnostic.related(b.clone(), "This element has the same id.");
        }
        if let Some(at) = first.last() {
            diagnostic.range = Some(at.clone());
            let note = match (
                first_row.map(crate::resource::row_key),
                last_row.map(crate::resource::row_key),
            ) {
                (Some(a), Some(b)) if a != b => {
                    format!("Rows {a} and {b} mount this id. Include the row key in the id.")
                }
                _ => "Another occurrence mounts this id. Give each occurrence a distinct id."
                    .to_owned(),
            };
            diagnostic = diagnostic.related(at.clone(), note);
        }
        diagnostic
    }
}

impl MountedIds {
    // A reference can precede its target, including in another root.
    pub(crate) fn check(
        &self,
        plan: &Plan,
        runner: &DevStyleSnapshot,
        census: &mut crate::census::Census,
    ) {
        // A row's label, dialog or drawing definition has an occurrence suffix. Its local
        // references use that same suffix. An unqualified lookup cannot.
        let local: BTreeSet<_> = self
            .references
            .iter()
            .map(|(name, ..)| name.as_str())
            .collect();
        let row_target = std::cell::LazyCell::new(|| crate::commands::row_targets(plan));
        let mut rows = BTreeMap::new();
        for (name, declared) in &self.names {
            if !local.contains(name.as_str()) && name.contains('@') && declared.id == PropId::Id {
                let site = runner.view_site(declared.first).unwrap().0 as usize;
                if let Some(raw) = repeated_id(plan, site) {
                    if !crate::svg_refs::referred(plan, site)
                        && !has_tag(plan, site, "dialog")
                        && *name == format!("{raw}@{}", declared.first)
                        && !row_target(site, &raw)
                    {
                        rows.entry(raw)
                            .or_insert_with(|| Declaration::new(declared.first, declared.id))
                            .add(declared.first);
                    }
                }
            }
        }
        for (name, declared) in self.names.iter().chain(&rows) {
            if declared.count > 1 {
                let site = runner.view_site(declared.first).unwrap();
                let owner = property_owner(runner, site, declared.id);
                let d = declared.duplicate(plan, runner, name);
                census.record_refusal(owner.clone(), d.actual(owner));
            }
        }
        for (name, site, id) in &self.references {
            if !self.names.contains_key(name) {
                census.refuse(property_owner(runner, *site, *id), nonconstant());
            }
        }
    }

    pub(in crate::projection::props) fn declare(
        &mut self,
        plan: &Plan,
        name: String,
        view: SsrViewId,
        id: PropId,
    ) {
        // An empty id names no target, even when many calls use the same default.
        if !name.is_empty() && !plan.facts.mounted_refs {
            self.names
                .entry(name)
                .or_insert_with(|| Declaration::new(view, id))
                .add(view);
        }
    }
}
