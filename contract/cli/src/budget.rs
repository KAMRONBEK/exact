//! Options inherited by compiler workers and child builds. Each program takes a fresh
//! monitor so a failed edit cannot stop the next one.

use crate::{CompileError, RelatedLocation};
use contract_syntax::{
    budget::{Budget, Excess, Measure},
    File,
};
use exact_diag::{memory, CompilationBudget, ComponentSites};
use serde_json::Value;

pub(crate) const ID: &str = "compile-budget";
const SITES: &str = "EXACT_COMPILER_MAX_SITES";
const MEMORY: &str = "EXACT_COMPILER_MAX_MEMORY";

/// Start a top-level command before launching workers. Only a build's own
/// compiler subprocesses inherit its command-line overrides.
pub fn clear_inherited() {
    std::env::remove_var(SITES);
    std::env::remove_var(MEMORY);
}

/// The two optional command-line overrides.
#[derive(Default)]
pub struct Limits {
    sites: Option<usize>,
    memory: Option<u64>,
}

impl Limits {
    /// Parse one flag, refusing repeated, empty and overflowing values.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), &'static str> {
        match name {
            "max-sites" if self.sites.is_none() => {
                self.sites = value.parse().ok().filter(|&n| n > 0);
                self.sites.ok_or("a positive site count")?;
            }
            "max-memory" if self.memory.is_none() => {
                self.memory = Some(size(value)?);
            }
            _ => return Err("one value per limit"),
        }
        Ok(())
    }

    /// Apply before starting compiler threads, as for the component cost report.
    pub fn request(&self) {
        if let Some(n) = self.sites {
            std::env::set_var(SITES, n.to_string());
        }
        if let Some(n) = self.memory {
            std::env::set_var(MEMORY, n.to_string());
        }
    }
}

pub(crate) fn size(value: &str) -> Result<u64, &'static str> {
    let invalid = "a positive size in bytes, KiB, MiB or GiB (for example 8GiB)";
    let (digits, unit) = value.split_at(value.bytes().take_while(u8::is_ascii_digit).count());
    let scale = match unit {
        "" | "B" => 1,
        "KiB" => 1024,
        "MiB" => 1024 * 1024,
        "GiB" => 1024 * 1024 * 1024,
        _ => return Err(invalid),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(scale))
        .filter(|&n| n > 0)
        .ok_or(invalid)
}

pub(crate) fn attach(file: &mut File, manifest: &Value) {
    let project = &manifest["compiler"];
    let sites = std::env::var(SITES)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .or_else(|| project["maxSites"].as_u64().and_then(|n| n.try_into().ok()));
    let memory = std::env::var(MEMORY)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .or_else(|| size(project["maxMemory"].as_str()?).ok());
    // The size of one value has a limit of its own, so every compile has a monitor.
    Budget::attach(file, sites, memory, |_| memory::bytes());
}

pub(crate) fn refusal(e: &Excess) -> CompileError {
    let (metric, unit, advice) = match e.measure {
        Measure::Memory => (
            memory::METRIC,
            "bytes",
            "Reduce repeated content or raise --max-memory (compiler.maxMemory in app.json).",
        ),
        Measure::Sites => (
            "expansion sites",
            "sites",
            "Reduce repeated content or raise --max-sites (compiler.maxSites in app.json).",
        ),
        Measure::Expressions => (
            "expressions in one value",
            "expressions",
            "Each value below is built from copies of the one before it. Where two fields read it under a condition, put the condition around the whole record. Where the value reads the clock, provide that reading under a name of its own.",
        ),
    };
    let mut message = format!(
        "Compilation stopped at phase={} pass={} with {metric} observed={} limit={} unit={unit}.",
        e.phase, e.pass, e.observed, e.limit
    );
    if !e.components.is_empty() {
        message.push_str(" Component sites");
        for (name, sites) in &e.components {
            message.push_str(&format!(" {name}={sites}"));
        }
        message.push('.');
    }
    message.push(' ');
    message.push_str(advice);
    let passed = e.values.iter().map(|value| RelatedLocation {
        span: value.span,
        file: None,
        note: format!(
            "`{}` of `{}` holds {} expressions",
            value.input, value.component, value.expressions
        ),
    });
    CompileError {
        pass: "compile",
        id: ID.into(),
        message,
        span: e.span,
        file: None,
        related: passed.collect(),
    }
}

/// Some native packagers return only the compiler's rendered message.
pub fn host_refusal(message: &str) -> Option<exact_diag::Diagnostic> {
    let body = message
        .split_once("[compile-budget] ")
        .map_or(message, |(_, body)| body);
    Some(diagnostic(message, parse_record(body)?))
}

/// Keep the place and the loss that the host reports.
pub fn from_host(d: &mut exact_diag::Diagnostic) {
    if let Some(refusal) = host_refusal(&d.message) {
        *d = exact_diag::Diagnostic {
            range: d.range.take(),
            related: std::mem::take(&mut d.related),
            lost: d.lost.take(),
            ..refusal
        };
    }
}

fn diagnostic(message: &str, budget: Box<CompilationBudget>) -> exact_diag::Diagnostic {
    use exact_diag::{ids, Applicability, Diagnostic, Fix};
    let id = ids::COMPILE_BUDGET;
    let mut diagnostic = Diagnostic::new(id, message).fix(Fix::command(
        "Explain the compiler budget",
        Applicability::None,
        ["exact", "explain", id.name],
    ));
    diagnostic.budget = Some(budget);
    diagnostic
}

impl CompileError {
    /// The same refusal in a build or development envelope.
    pub fn budget_diagnostic(&self) -> Option<exact_diag::Diagnostic> {
        Some(diagnostic(&self.message, self.budget()?))
    }

    pub(crate) fn budget(&self) -> Option<Box<CompilationBudget>> {
        if self.id != ID {
            return None;
        }
        parse_record(&self.message)
    }
}

// The field names travel through the compiler's text interface, including native packagers.
fn parse_record(message: &str) -> Option<Box<CompilationBudget>> {
    let message = message.strip_prefix("Compilation stopped at ")?;
    let (header, rest) = message.split_once(". ")?;
    let field = |key: &str| header.split_whitespace().find_map(|s| s.strip_prefix(key));
    let unit = field("unit=")?;
    let mut components = Vec::new();
    if let Some(counts) = rest.strip_prefix("Component sites ") {
        for pair in counts.split_once(". ")?.0.split_whitespace() {
            let (name, n) = pair.rsplit_once('=')?;
            components.push(ComponentSites {
                name: name.into(),
                sites: n.parse().ok()?,
            });
        }
    }
    Some(Box::new(CompilationBudget {
        phase: field("phase=")?.into(),
        pass: field("pass=")?.parse().ok()?,
        metric: if unit == "bytes" {
            memory::METRIC
        } else {
            unit
        }
        .into(),
        unit: unit.into(),
        observed: field("observed=")?.parse().ok()?,
        limit: field("limit=")?.parse().ok()?,
        components,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_crossings_survive_selection_and_lowering() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let source = "component App:\n  view:\n    column:\n      Row()\n      Row()\ncomponent Row:\n  view:\n    text \"ok\"\n";
        // The second expansion starts within the first selection pass.
        for (phase, crossing) in [("select", 1), ("expand", 3), ("lower", 1)] {
            let mut file = contract_syntax::parse(source).unwrap();
            let count = AtomicUsize::new(0);
            Budget::attach(&mut file, None, Some(100), move |at| {
                Some(
                    if at == phase && count.fetch_add(1, Ordering::Relaxed) + 1 == crossing {
                        101
                    } else {
                        100
                    },
                )
            });
            let err = crate::compile_file(file, None).err().expect("must refuse");
            let record = err.budget().unwrap();
            assert_eq!(record.phase, phase, "{err}");
            assert_eq!(record.pass, 1);
            assert_eq!((record.observed, record.limit), (101, 100));
            assert_eq!(
                record.components,
                [ComponentSites {
                    name: "Row".into(),
                    sites: 2
                }]
            );
        }
    }

    /// The chain ends in a value of 10,000 expressions, far below the limit of one value.
    #[test]
    fn a_refusal_for_sites_or_memory_names_the_chain_of_a_large_value() {
        let mut source = String::from(
            "type R = { a: string, b: string }\ncomponent App:\n  state s = \"first\"\n  state on = false\n  view:\n    Stage0(r0=R(a=s, b=s), on=on)\ncomponent Stage0(r0: R, on: bool):\n",
        );
        for stage in 0..10 {
            let next = stage + 1;
            source += &format!("  provide:\n    r{next} = R(a=(on ? r{stage}.a + \"!\" : \"\"), b=(on ? r{stage}.b : \"-\"))\n    on\n  view:\n    Stage{next}()\ncomponent Stage{next}:\n  inject:\n    r{next}: R\n    on: bool\n");
        }
        source += "  view:\n    column:\n";
        source += &"      text(r10.a)\n".repeat(8);
        for (sites, memory) in [(Some(6), None), (None, Some(100))] {
            let mut file = contract_syntax::parse(&source).unwrap();
            Budget::attach(&mut file, sites, memory, |phase| {
                Some(if phase == "lower" { 101 } else { 100 })
            });
            let err = crate::compile_file(file, None).err().expect("must refuse");
            assert_eq!(err.id, ID);
            let notes: Vec<_> = err.related.iter().map(|r| r.note.as_str()).collect();
            assert_eq!(notes.len(), 11, "{err}: {notes:?}");
            assert!(
                notes[10].starts_with("`r10` of `Stage10` holds "),
                "{notes:?}"
            );
        }
    }

    #[test]
    fn a_sample_inside_lowering_stops_at_the_current_node() {
        let rows = "      text \"row\"\n".repeat(1100);
        let src = format!("component App:\n  view:\n    column:\n{rows}");
        let mut file = contract_syntax::parse(&src).unwrap();
        let entered = std::sync::atomic::AtomicBool::new(false);
        Budget::attach(&mut file, None, Some(100), move |phase| {
            let over = phase == "lower" && entered.swap(true, std::sync::atomic::Ordering::Relaxed);
            over.then_some(101)
        });
        let err = crate::compile_file(file, None).err().expect("must refuse");
        assert_eq!(err.budget().unwrap().phase, "lower");
        assert_eq!(err.span.line, 1026);
    }

    #[test]
    fn a_retry_that_crosses_the_limit_refuses_the_accepted_plan() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let source = "component App:
  view:
    column:
      Choice(on=false)
component Choice(on: bool):
  view:
    column role=\"group\" aria-label=\"choice\":
      if on:
        text \"On\"
      else:
        text \"Off\"
";
        // Lowering samples first, then the expansion without the other arm, then its lowering.
        for stop in [2, 3] {
            let mut file = contract_syntax::parse(source).unwrap();
            let reached = std::sync::Arc::new(AtomicUsize::new(0));
            let at = reached.clone();
            Budget::attach(&mut file, None, Some(100), move |phase| {
                let next = at.load(Ordering::Relaxed) + 1;
                let wanted = if next == 2 { "expand" } else { "lower" };
                if phase == wanted {
                    at.store(next, Ordering::Relaxed);
                }
                Some(if next == stop && phase == wanted {
                    101
                } else {
                    100
                })
            });
            let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
            let analysis = contract_analyze::check(&checked).unwrap();
            reached.store(0, Ordering::Relaxed);
            let profile = contract_lower::Profile::Web;
            let lowered =
                contract_lower::lower_all(&checked, &analysis, None, false, profile, None);
            assert!(file.excess().is_some(), "{stop}: {reached:?}");
            assert!(lowered.is_err(), "{stop}");
        }
    }

    #[test]
    fn a_host_message_keeps_its_measurements_inside_other_text() {
        let mut file =
            contract_syntax::parse("component App:\n  view:\n    text \"ok\"\n").unwrap();
        Budget::attach(&mut file, None, Some(100), |_| Some(101));
        let mut excess = crate::compile_file(file, None).err().expect("must refuse");
        let plain = excess.budget().unwrap();
        excess.message = excess
            .message
            .replace(" Reduce", " Component sites Karte.Öl=7. Reduce");
        let message = format!(
            "Linux build: app.contract:3:5: [compile-budget] {}\nThe log is in build. Read it. ",
            excess.message
        );
        let text = "component App:\n";
        let range = exact_diag::Range::in_text("app.contract", text, 0, 9);
        let mut finding = exact_diag::Diagnostic::new(exact_diag::ids::CHECK_FINDING, message)
            .range(range.clone())
            .related(range.clone(), "called here")
            .lost("No package was produced.");
        from_host(&mut finding);
        assert_eq!(finding.id, ID);
        assert_eq!(finding.range, Some(range));
        assert_eq!(finding.related.len(), 1);
        assert_eq!(finding.lost.as_deref(), Some("No package was produced."));
        let record = finding.budget.unwrap();
        let components = vec![ComponentSites {
            name: "Karte.Öl".into(),
            sites: 7,
        }];
        assert_eq!(
            *record,
            CompilationBudget {
                components,
                ..*plain
            }
        );
    }

    #[test]
    fn malformed_limits_never_disable_a_budget() {
        for value in ["0", "-1", "1.5GiB", "1Bextra", "18446744073709551615GiB"] {
            assert!(
                Limits::default().set("max-memory", value).is_err(),
                "{value}"
            );
        }
        for value in ["", "0", "-1", "one", "18446744073709551616"] {
            assert!(
                Limits::default().set("max-sites", value).is_err(),
                "{value}"
            );
        }
    }
}
