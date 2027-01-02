//! What the visitor and the server's log get when a request route has no page (LLP 1153.004 §5).
use super::{Answer, Plan};
use crate::{diagnostic, provenance::NodeRanges};
use exact_diag::{Diagnostic, Range};
use exact_plan::{BindingsId, ResourcesId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const PAGE: &str = "<!doctype html><title>Server error</title><h1>This route cannot be served</h1>";

#[derive(Clone, Debug)]
pub(super) struct Refusal {
    /// It can quote a parameter or a reply when a request caused it.
    pub why: String,
    pub cause: Cause,
}

#[derive(Clone, Debug)]
pub(super) struct Cause {
    code: String,
    /// The part of the plan: `node:3` or `binding:7`, as the census names it, or `resource:item`.
    site: String,
}

impl Refusal {
    pub fn at(site: String, refusal: impl Into<Self>) -> Self {
        let mut refusal = refusal.into();
        refusal.cause.site = site;
        refusal
    }

    pub fn resource(name: &str, refusal: impl Into<Self>) -> Self {
        Self::at(format!("resource:{name}"), refusal)
    }

    /// A fault of the machine or the host, and not of the app.
    pub fn environment(why: impl Into<String>) -> Self {
        Diagnostic::new(diagnostic::IO, why).into()
    }
}

impl From<Diagnostic> for Refusal {
    fn from(d: Diagnostic) -> Self {
        Self {
            why: d.message,
            cause: Cause {
                code: d.id,
                site: String::new(),
            },
        }
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Diagnostic::new(diagnostic::STATIC, why).into()
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// The file, line and column of a declaration. The file is an index into [`Places::files`].
type Place = (usize, usize, usize);

/// Where the app declares each part of the plan that a refusal can name. A deployed server has
/// no sources, so the build computes it.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Places {
    files: Vec<String>,
    nodes: Vec<Option<Place>>,
    bindings: Vec<Option<Place>>,
    resources: BTreeMap<String, Place>,
}

impl Places {
    pub fn new(plan: &Plan) -> Self {
        let mut places = Self::default();
        let Some((map, app)) = plan.places else {
            return places;
        };
        let mut ranges = NodeRanges::new(map);
        places.bindings = vec![None; plan.bindings.len()];
        for (site, node) in plan.nodes.iter().enumerate() {
            let declared = ranges.range(site, app).ok();
            let declared = declared.map(|range| places.place(range));
            places.nodes.push(declared);
            for id in node.bindings.iter() {
                if places.bindings[id.0 as usize].is_none() {
                    let binding = plan.binding(BindingsId(id.0));
                    let written = ranges.binding(site, &binding, app);
                    let written = written.map(|range| places.place(range));
                    places.bindings[id.0 as usize] = written.or(declared);
                }
            }
        }
        for (i, row) in plan.resources.iter().enumerate() {
            if let Some(range) = ranges.resource(ResourcesId(i as u32), app) {
                let place = places.place(range);
                places.resources.insert(plan.str(row.name).into(), place);
            }
        }
        places
    }

    fn place(&mut self, range: Range) -> Place {
        let known = self.files.iter().position(|file| *file == range.file);
        let file = known.unwrap_or_else(|| {
            self.files.push(range.file);
            self.files.len() - 1
        });
        (file, range.line, range.column)
    }

    fn find(&self, site: &str) -> Option<String> {
        let (kind, id) = site.split_once(':')?;
        let row = |rows: &[Option<Place>]| {
            let index: usize = id.split(':').next()?.parse().ok()?;
            *rows.get(index)?
        };
        let (file, line, column) = match kind {
            "node" => row(&self.nodes),
            "binding" => row(&self.bindings),
            "resource" => self.resources.get(id).copied(),
            _ => None,
        }?;
        Some(format!("{}:{line}:{column}", self.files.get(file)?))
    }

    /// Gives a refused answer its page and its log line. The line has the pattern of the route and
    /// not its address. It has the reason only if the build knew it, because a later one can quote
    /// the request.
    pub fn explain(&self, answer: &mut Answer, pattern: &str, prepared: bool) {
        let Some(cause) = answer.cause.take() else {
            return;
        };
        let why = answer.refusal.clone().filter(|_| prepared);
        let parts = [self.find(&cause.site), Some(cause.code), why];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        answer.html = PAGE.into();
        answer.log = Some(format!("Cannot serve {pattern}: {}", parts.join(": ")));
    }
}
