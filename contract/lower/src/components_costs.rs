//! The sharing decisions of one candidate plan, before it has any rows (LLP 1243.002 D4).
use crate::components::{ContextKey, Prepared};
use crate::components_admit_sites::{Cause, UseEntry};
use crate::{FramingCensus, LowerError};
use contract_syntax::{Attr, Component, Expanded, Expr, File, Instance, Node, Span};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[cfg(test)]
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct AdmissionWork {
    pub(crate) walks: usize,
    pub(crate) nodes: usize,
    /// Folds of the design admission made.
    pub(crate) foldings: usize,
    /// Expanded style values admission checked.
    pub(crate) style_checks: usize,
    /// Prior values in the buckets searched by admission.
    pub(crate) style_probes: usize,
    /// Conditions and arms of style values that admission prepared to compare.
    pub(crate) style_parts: usize,
}

/// Source names and the destination for a compile's provisional admission records.
pub struct CostOutput {
    /// Paths as shown in the development map, in source order.
    pub files: Arc<[String]>,
    /// Replace the previous candidate's records before lowering starts.
    pub write: Box<dyn Fn(&[u8]) -> Result<(), String> + Send + Sync>,
}

impl CostOutput {
    /// First line of a report, also present before admission completes.
    pub const HEADER: &'static [u8] = b"{\"kind\":\"version\",\"version\":1}\n";
}

/// Calls at one place of the source that stay inline for one reason.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Refused {
    reason: &'static str,
    /// What around the calls causes it.
    blocker: Option<Value>,
    calls: usize,
}

impl Refused {
    /// The most frequent reason, the first one on a tie.
    fn most(all: &[Self]) -> Option<&Self> {
        all.iter().rev().max_by_key(|cause| cause.calls)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Detail {
    files: Arc<[String]>,
    blockers: BTreeMap<String, Value>,
    /// Why the calls at each place stay inline.
    sites: BTreeMap<(String, Span), Vec<Refused>>,
    rows: Vec<u8>,
}

impl Detail {
    pub(crate) fn new(output: &CostOutput) -> Self {
        Self {
            files: output.files.clone(),
            blockers: BTreeMap::new(),
            sites: BTreeMap::new(),
            rows: Vec::new(),
        }
    }

    pub(crate) fn at(&self, kind: &str, name: &str, span: Span) -> Value {
        json!({"kind":kind, "name":name, "file":self.files.get(span.source_id as usize),
            "line":span.line, "col":span.col})
    }

    pub(crate) fn block(&mut self, name: &str, blocker: Value) {
        self.blockers.insert(name.to_owned(), blocker);
    }

    pub(crate) fn attribute(&mut self, name: &str, a: &Attr) {
        let mut at = self.at("attribute", &a.name, a.span);
        if let Expr::Ident(input, _) = &a.value {
            at["argument"] = json!(input);
        }
        self.block(name, at);
    }

    /// Forget an earlier admission of the file.
    pub(crate) fn start(&mut self) {
        self.blockers.clear();
        self.sites.clear();
    }

    /// The next pass examines every call of the components in `keep` again.
    pub(crate) fn restart(&mut self, keep: &BTreeSet<String>) {
        self.sites.retain(|(name, _), _| !keep.contains(name));
    }

    /// Record the calls that a pass found in `all` and that stay inline for `reasons`.
    pub(crate) fn sites(
        &mut self,
        name: &str,
        all: &[UseEntry<'_>],
        reasons: &BTreeMap<(Span, u32, Option<ContextKey>), &'static str>,
        styles: &BTreeMap<&str, &[Attr]>,
    ) {
        for site in all {
            let Some(&reason) = reasons.get(&(site.span, site.chain, site.context)) else {
                continue;
            };
            let blocker = site.around.map(|cause| self.around(cause, styles));
            let causes = self.sites.entry((name.to_owned(), site.span)).or_default();
            match causes
                .iter_mut()
                .find(|c| c.reason == reason && c.blocker == blocker)
            {
                Some(cause) => cause.calls += 1,
                None => causes.push(Refused {
                    reason,
                    blocker,
                    calls: 1,
                }),
            }
        }
    }

    /// The node around a call that keeps it inline, with the attribute that makes it do so.
    fn around(&self, cause: Cause<'_>, styles: &BTreeMap<&str, &[Attr]>) -> Value {
        let (tag, attrs) = match cause.node {
            Node::Element { tag, attrs, .. } => (tag.as_str(), &attrs[..]),
            Node::Use { name, span, .. } => return self.at("call", name, *span),
            node => return self.at("style", "with style", node.span()),
        };
        let mut at = self.at("element", tag, cause.node.span());
        // An element's own attribute replaces the same one of its class.
        let class = crate::class::rows(attrs, &|name| styles.get(name).copied(), &[]);
        let class = class.ok().flatten().map_or_else(Vec::new, |(_, rows)| rows);
        let written = cause.attrs.iter().find_map(|name| {
            let mut rows = attrs.iter().rev().chain(class.iter().rev());
            rows.find(|a| a.name == *name)
        });
        if let Some(a) = written {
            at["attribute"] = self.at("attribute", &a.name, a.span);
        } else if let [name @ ("appearance" | "listStyle")] = cause.attrs {
            // Without it a button and a list have the look of the platform.
            at["attribute"] = json!({"kind": "attribute", "name": name});
        }
        at
    }

    pub(crate) fn uncovered(&mut self, owner: &str, child: &str, span: Span) {
        let mut at = self.at("child", child, span);
        at["reason"] = json!(self
            .sites
            .get(&(child.to_owned(), span))
            .and_then(|causes| Refused::most(causes))
            .map_or("ambiguous-use-span", |cause| cause.reason));
        self.block(owner, at);
    }

    fn record(&mut self, row: Value) {
        serde_json::to_writer(&mut self.rows, &row).unwrap();
        self.rows.push(b'\n');
    }
}

#[derive(Default, Clone, Copy)]
struct Calls {
    instances: usize,
    shared: usize,
}

impl Calls {
    fn add(&mut self, shared: bool) {
        if shared {
            self.shared += 1;
        } else {
            self.instances += 1;
        }
    }

    fn copied(self) -> usize {
        self.instances - self.shared
    }

    fn describe(self, row: &mut Value, reason: Option<&str>, blocker: Option<&Value>) {
        let copied = self.copied();
        row["shared"] = json!(self.shared);
        row["copied"] = json!(copied);
        row["decision"] = json!(match (self.shared, copied) {
            (0, 0) => "unused",
            (0, _) => "copied",
            (_, 0) => "shared",
            _ => "mixed",
        });
        if copied != 0 {
            row["reason"] = json!(reason.unwrap_or("children-own-state"));
            if let Some(blocker) = blocker {
                row["blocker"] = blocker.clone();
            }
        }
    }
}

type Sites<'a> = BTreeMap<&'a str, BTreeMap<Span, Calls>>;

fn count_calls(
    full: &Expanded,
    prepared: Option<&Prepared>,
    mut visit: impl FnMut(&str, Span, bool),
) {
    let mut count = |instances: Option<&[Instance]>, body: &Component| {
        for instance in instances.unwrap_or_default().iter().skip(1) {
            visit(&instance.component, instance.call, false);
        }
        for node in Node::walk(&body.view) {
            if let Node::Use { name, span, .. } = node {
                // A body that stays as written has no instances, and shares every call in it.
                if instances.is_none() {
                    visit(name, *span, false);
                }
                visit(name, *span, true);
            }
        }
    };
    let ex = prepared.map_or(full, |p| &p.expanded);
    count(Some(&ex.instances), &ex.root);
    if let Some(p) = prepared {
        let bodies: BTreeMap<_, _> = p.called.iter().map(|c| (&c.name, c)).collect();
        for (name, _) in p.defs.keys() {
            count(ex.body_instances.get(name).map(Vec::as_slice), bodies[name]);
        }
    }
}

/// Use the same calls as the cost report without retaining argument or blocker records.
pub(crate) fn budget_counts(file: &File, full: &Expanded, prepared: Option<&Prepared>) {
    let Some(budget) = file.budget().filter(|b| b.tracks_memory()) else {
        return;
    };
    let mut totals: BTreeMap<_, _> = file
        .components
        .iter()
        .skip(1)
        .map(|c| (c.name.as_str(), Calls::default()))
        .collect();
    count_calls(full, prepared, |name, _, shared| {
        if let Some(calls) = totals.get_mut(name) {
            calls.add(shared);
        }
    });
    let totals = file.components.iter().skip(1).map(|c| {
        let calls = &totals[c.name.as_str()];
        (
            c.declared_name().to_owned(),
            calls.instances.max(calls.shared),
        )
    });
    budget.components(contract_syntax::budget::Budget::top(totals));
}

impl FramingCensus {
    /// Take the admission records of the plan selected by lowering.
    pub fn into_cost_rows(self) -> Vec<u8> {
        self.detail.map_or_else(Vec::new, |d| d.rows)
    }

    pub(crate) fn admission(
        &mut self,
        output: &CostOutput,
        file: &File,
        full: &Expanded,
        prepared: Option<&Prepared>,
    ) -> Result<(), LowerError> {
        let Some(detail) = self.detail.as_deref_mut() else {
            return Ok(());
        };
        let mut sites: Sites = file
            .components
            .iter()
            .map(|c| (c.name.as_str(), BTreeMap::new()))
            .collect();
        let mut arguments = BTreeMap::new();
        for c in &file.components {
            for node in Node::walk(&c.view) {
                if let Node::Use {
                    name, args, span, ..
                } = node
                {
                    arguments.insert(*span, args);
                    if let Some(calls) = sites.get_mut(name.as_str()) {
                        calls.entry(*span).or_default();
                    }
                }
            }
        }
        count_calls(full, prepared, |name, span, shared| {
            if let Some(calls) = sites.get_mut(name) {
                calls.entry(span).or_default().add(shared);
            }
        });

        let reasons: BTreeMap<_, _> = self
            .components
            .iter()
            .zip(file.components.iter().skip(1))
            .map(|(entry, c)| {
                debug_assert_eq!(entry.name, c.name);
                (
                    c.name.as_str(),
                    (c.declared_name(), entry.rejection_reason.as_deref()),
                )
            })
            .collect();
        detail.rows.extend_from_slice(CostOutput::HEADER);
        for (i, c) in file.components.iter().enumerate() {
            let calls = &sites[c.name.as_str()];
            let mut component = detail.at("component", c.declared_name(), c.span);
            component["id"] = json!(c.name);
            if i == 0 {
                component["decision"] = json!("root");
                component["shared"] = json!(0);
                component["copied"] = json!(0);
                detail.record(component);
                continue;
            }
            let total = calls.values().fold(Calls::default(), |mut sum, count| {
                sum.instances += count.instances;
                sum.shared += count.shared;
                sum
            });
            let (_, reason) = reasons[c.name.as_str()];
            let mut blocker = detail.blockers.remove(&c.name);
            if let Some(child) = blocker.as_mut().filter(|b| b["kind"] == "child") {
                // Two imports can declare the same name. Resolve the reason by the program id.
                let key = child["name"].as_str().unwrap();
                let (name, why) = reasons.get(key).copied().unwrap_or((key, None));
                let name = json!(name);
                child["id"] = child["name"].take();
                child["name"] = name;
                if child["reason"].is_null() {
                    child["reason"] = json!(why.unwrap_or("cannot-copy-child"));
                }
            }
            let refused = |span| {
                let causes = detail.sites.get(&(c.name.clone(), span));
                causes.map_or(&[][..], Vec::as_slice)
            };
            // A blocker of the component says more than the places of its calls.
            let whole = reason.filter(|_| blocker.is_some());
            let most_copies = calls
                .iter()
                .rev()
                .filter(|(_, count)| count.copied() > 0)
                .max_by_key(|(_, count)| count.copied());
            let cause = reason.or_else(|| {
                let (&span, _) = most_copies?;
                Some(Refused::most(refused(span))?.reason)
            });
            total.describe(&mut component, cause, blocker.as_ref());
            if cause.is_some() && blocker.is_none() {
                if let Some((&span, _)) = most_copies {
                    component["blocker"] = detail.at("call", c.declared_name(), span);
                }
            }
            let mut rows = vec![component];
            for (&span, &count) in calls {
                let mut call = detail.at("call", c.declared_name(), span);
                call["id"] = json!(c.name);
                let causes = if whole.is_none() { refused(span) } else { &[] };
                let most = Refused::most(causes);
                let why = most.map(|cause| cause.reason).or(reason);
                let around = most.map_or(blocker.as_ref(), |cause| cause.blocker.as_ref());
                count.describe(&mut call, why, around);
                if count.copied() > 0 && causes.len() > 1 {
                    let causes = causes.iter().map(|cause| {
                        let mut row = json!({"reason": cause.reason, "calls": cause.calls});
                        if let Some(blocker) = &cause.blocker {
                            row["blocker"] = blocker.clone();
                        }
                        row
                    });
                    call["causes"] = causes.collect();
                }
                if let Some(input) = call["blocker"]["argument"].as_str() {
                    if let Some(a) = arguments
                        .get(&span)
                        .and_then(|args| args.iter().find(|a| a.name == input))
                    {
                        call["argument"] = detail.at("argument", &a.name, a.span);
                    }
                }
                rows.push(call);
            }
            for row in rows {
                detail.record(row);
            }
        }
        (output.write)(&detail.rows).map_err(|message| LowerError {
            id: "contract-output-write",
            message,
            span: file.components[0].span,
        })
    }
}

pub(crate) fn detail<'a>(census: &'a mut Option<&mut FramingCensus>) -> Option<&'a mut Detail> {
    census.as_mut()?.detail.as_deref_mut()
}

impl Detail {
    pub(crate) fn declaration(
        &mut self,
        c: &Component,
        reason: &str,
        ambient: Option<(&str, &str, Span)>,
    ) {
        let decl = match reason {
            "task-needs-inline-owner" => c.tasks.first().map(|t| self.at("task", &t.name, t.span)),
            "has-host-or-ambient-decls" | "has-state-action-or-host-decls" => ambient
                .map(|(kind, name, span)| self.at(kind, name, span))
                .or_else(|| c.states.first().map(|s| self.at("state", &s.name, s.span)))
                .or_else(|| {
                    c.actions
                        .first()
                        .map(|a| self.at("action", &a.name, a.span))
                }),
            _ => None,
        };
        if let Some(at) = decl {
            self.block(&c.name, at);
        }
    }

    pub(crate) fn guards(
        &mut self,
        file: &File,
        guards: &crate::components_empty::EmptyProps,
        keep: &std::collections::BTreeSet<String>,
    ) {
        for c in file
            .components
            .iter()
            .filter(|c| guards.contains_key(&c.name))
        {
            for n in Node::walk(&c.view) {
                if let Node::Use { name, span, .. } = n {
                    if !keep.contains(name) || guards.contains_key(name) {
                        self.block(&c.name, self.at("child", name, *span));
                        break;
                    }
                }
            }
        }
    }
}
