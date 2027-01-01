//! The diagnostic record (LLP 1172.025 A5): one record type for every layer.
//!
//! The compiler, the bake, the runtime, the driver, the build, setup and the
//! CLI each report a problem as a [`Diagnostic`]. A record names its id from
//! the diagnostic table (`tables/diagnostics.toml`), the authored range, what
//! was lost, expected and actual, related locations, the host fact involved,
//! its fixes and a doc anchor; consequences sit under their root cause.
//!
//! The ids are generated from the table as constants in [`ids`], so a producer
//! cannot name an id the table does not hold. This crate depends on no layer
//! above it, and is a developer tool's: nothing of it links into an app.

mod apply;
pub mod catalog;
pub mod memory;
mod render;
mod revision;

pub use apply::{plan_edits, plan_file, EditError, PlannedFile};
pub use render::{render, render_argv};
pub use revision::revision;

use serde::{Deserialize, Serialize};

/// The diagnostic ids, one constant per row of `tables/diagnostics.toml`.
pub mod ids {
    use super::{Class, Id, Severity};
    include!(concat!(env!("OUT_DIR"), "/ids.rs"));
}

/// What a record says about the command that reported it. The CLI's exit
/// code follows the class: findings, usage, environment, internal error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// A problem in what was checked: the author's source, app or tree.
    Finding,
    /// The command was asked wrongly.
    Usage,
    /// The machine lacks something the command needs.
    Environment,
    /// A defect in Exact itself.
    Internal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Error,
    /// Counted only under `--strict` (LLP 1172.010 E6).
    Warning,
}

/// A row of the diagnostic table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    pub name: &'static str,
    pub class: Class,
    pub severity: Severity,
    pub title: &'static str,
}

impl Id {
    /// The anchor of this id's entry in the generated reference page.
    pub fn doc(&self) -> String {
        format!("diag/REFERENCE.md#{}", self.name)
    }
}

/// A byte range in a source, with the line and column of its start (both
/// counted from 1, the column in characters) for a reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

impl Range {
    /// The range `start..end` of `text`, which is the content of `file`.
    /// Each end is clamped into the text and back to the start of the
    /// character it falls in, so an offset from any source cannot split one.
    pub fn in_text(file: impl Into<String>, text: &str, start: usize, end: usize) -> Range {
        let clamp = |at: usize| {
            let mut at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let (start, end) = (clamp(start), clamp(end));
        let before = &text[..start];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let column = before[line_start..].chars().count() + 1;
        Range {
            file: file.into(),
            start,
            end: end.max(start),
            line,
            column,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Related {
    pub range: Range,
    pub note: String,
}

/// The platform fact a record turns on, such as what a host does not support.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostFact {
    pub host: String,
    pub fact: String,
}

/// How safely a fix may be applied without a reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Applicability {
    /// Correct as it stands: `exact fix` applies it, an agent may run it.
    MachineApplicable,
    /// Likely right; read it first.
    PossiblyWrong,
    /// The next step, which a reader must complete.
    None,
}

impl Applicability {
    /// The level for a person reading a terminal.
    pub fn describe(self) -> &'static str {
        match self {
            Applicability::MachineApplicable => "machine-applicable",
            Applicability::PossiblyWrong => "possibly wrong: read it first",
            Applicability::None => "a step to complete",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fix {
    pub title: String,
    pub applicability: Applicability,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Action {
    /// A structured edit. Each file names the revision it applies to.
    Edit { files: Vec<FileEdit> },
    /// A command to run, as its arguments. A command reads the state it acts
    /// on when it runs, so it carries no revision.
    Command { argv: Vec<String> },
}

/// Replacements in one file, which apply only while the file's content has
/// the given revision ([`revision`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEdit {
    pub file: String,
    pub revision: String,
    pub replacements: Vec<Replacement>,
}

/// Replace bytes `start..end` with `text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Fix {
    pub fn command<S: Into<String>>(
        title: impl Into<String>,
        applicability: Applicability,
        argv: impl IntoIterator<Item = S>,
    ) -> Fix {
        let argv = argv.into_iter().map(Into::into).collect();
        Fix {
            title: title.into(),
            applicability,
            action: Action::Command { argv },
        }
    }

    pub fn edit(
        title: impl Into<String>,
        applicability: Applicability,
        files: Vec<FileEdit>,
    ) -> Fix {
        Fix {
            title: title.into(),
            applicability,
            action: Action::Edit { files },
        }
    }
}

/// Work observed at the first compiler budget crossing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompilationBudget {
    pub phase: String,
    pub pass: usize,
    pub metric: String,
    pub unit: String,
    pub observed: u64,
    pub limit: u64,
    pub components: Vec<ComponentSites>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentSites {
    pub name: String,
    pub sites: usize,
}

/// One problem, with the problems it caused grouped under it.
///
/// Common fields are always present. A compiler budget refusal also carries its measurements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub id: String,
    pub class: Class,
    pub severity: Severity,
    pub message: String,
    /// The authored range the problem is in.
    pub range: Option<Range>,
    /// What the author loses because of it, such as "Nothing ran."
    pub lost: Option<String>,
    pub expected: Option<String>,
    pub actual: Option<String>,
    pub related: Vec<Related>,
    pub host_fact: Option<HostFact>,
    /// At least one: a refusal carries its fix (P13).
    pub fixes: Vec<Fix>,
    pub doc: String,
    pub consequences: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Box<CompilationBudget>>,
}

impl Diagnostic {
    pub fn new(id: Id, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            id: id.name.to_string(),
            class: id.class,
            severity: id.severity,
            message: message.into(),
            range: None,
            lost: None,
            expected: None,
            actual: None,
            related: Vec::new(),
            host_fact: None,
            fixes: Vec::new(),
            doc: id.doc(),
            consequences: Vec::new(),
            budget: None,
        }
    }

    pub fn range(mut self, range: Range) -> Self {
        self.range = Some(range);
        self
    }

    pub fn lost(mut self, lost: impl Into<String>) -> Self {
        self.lost = Some(lost.into());
        self
    }

    pub fn expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }

    pub fn actual(mut self, actual: impl Into<String>) -> Self {
        self.actual = Some(actual.into());
        self
    }

    pub fn related(mut self, range: Range, note: impl Into<String>) -> Self {
        self.related.push(Related {
            range,
            note: note.into(),
        });
        self
    }

    pub fn host_fact(mut self, host: impl Into<String>, fact: impl Into<String>) -> Self {
        self.host_fact = Some(HostFact {
            host: host.into(),
            fact: fact.into(),
        });
        self
    }

    pub fn fix(mut self, fix: Fix) -> Self {
        self.fixes.push(fix);
        self
    }

    pub fn consequence(mut self, consequence: Diagnostic) -> Self {
        self.consequences.push(consequence);
        self
    }
}

/// The JSON schema of a record, with its parts under `$defs`.
pub const RECORD_SCHEMA: &str = include_str!("../tables/record.schema.json");
