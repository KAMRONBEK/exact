//! Walks the diagnostic table: every id has a fixture whose record is well
//! formed and carries a fix, and every machine-applicable fix of its record
//! and consequences, applied together to the failing input, gives the
//! repaired input (LLP 1172.025 A5, P13).

use std::collections::BTreeMap;

use exact_diag::catalog::{Entry, FixtureFile, ENTRIES, ID_BUDGET};

#[path = "support/seeded.rs"]
mod seeded;
use exact_diag::{ids, plan_edits, render_argv, Action, Applicability, Diagnostic};

type Tree = BTreeMap<String, Vec<u8>>;

fn tree(files: &[FixtureFile]) -> Tree {
    files
        .iter()
        .map(|f| (f.path.to_string(), f.bytes.to_vec()))
        .collect()
}

fn show(tree: &Tree) -> String {
    tree.iter()
        .map(|(path, bytes)| format!("--- {path}\n{}", String::from_utf8_lossy(bytes)))
        .collect()
}

/// A record and its consequences, depth first.
fn every(d: &Diagnostic) -> Vec<&Diagnostic> {
    let mut out = vec![d];
    out.extend(d.consequences.iter().flat_map(every));
    out
}

/// Every machine-applicable fix of the record, consequences included.
fn machine_fixes(record: &Diagnostic) -> Vec<&exact_diag::Fix> {
    let fixes = every(record).into_iter().flat_map(|d| &d.fixes);
    fixes
        .filter(|f| f.applicability == Applicability::MachineApplicable)
        .collect()
}

/// The input after every fix: the edits merged and checked together, and
/// each command, in order, a line of `command`.
fn apply(fixes: &[&exact_diag::Fix], input: &Tree) -> Result<Tree, String> {
    let mut out = input.clone();
    let mut edits = Vec::new();
    let mut commands = String::new();
    for fix in fixes {
        match &fix.action {
            Action::Command { argv } => commands.push_str(&format!("{}\n", render_argv(argv))),
            Action::Edit { files } => edits.extend(files),
        }
    }
    if !commands.is_empty() {
        out.insert("command".to_string(), commands.into_bytes());
    }
    let read = |file: &str| {
        input
            .get(file)
            .cloned()
            .ok_or_else(|| format!("no {file} in input"))
    };
    for planned in plan_edits(&edits, read).map_err(|e| format!("{e:?}"))? {
        out.insert(planned.file, planned.bytes);
    }
    Ok(out)
}

fn check_entries(entries: &[Entry]) -> Vec<String> {
    let mut failures = Vec::new();
    for entry in entries {
        if entry.input.is_empty() {
            failures.push(format!("{}: no input fixture; add input/", entry.id.name));
        }
        let name = entry.id.name;
        let record: Diagnostic = match serde_json::from_str(entry.record) {
            Ok(record) => record,
            Err(e) => {
                failures.push(format!("{name}: record.json is not a record: {e}"));
                continue;
            }
        };
        let header_agrees = record.id == name
            && record.class == entry.id.class
            && record.severity == entry.id.severity
            && record.doc == entry.id.doc();
        if !header_agrees {
            failures.push(format!(
                "{name}: the record's id, class, severity or doc disagrees with the table"
            ));
        }
        if name == ids::SESSION_NOTHING_TO_UNDO.name {
            if !record.fixes.is_empty() {
                failures.push(format!("{name}: an exhausted undo has no fix"));
            }
        } else if record.fixes.is_empty() {
            failures.push(format!("{name}: the record carries no fix (P13)"));
        }
        let input = tree(entry.input);
        let repaired = tree(entry.repaired);
        let fixes = machine_fixes(&record);
        match (fixes.is_empty(), repaired.is_empty()) {
            (true, true) => {}
            (true, false) => failures.push(format!(
                "{name}: repaired/ exists but no fix is machine-applicable"
            )),
            (false, true) => failures.push(format!(
                "{name}: a fix is machine-applicable but repaired/ is missing"
            )),
            (false, false) => match apply(&fixes, &input) {
                Ok(out) if out == repaired => {}
                Ok(out) => failures.push(format!(
                    "{name}: the fix gives\n{}\nbut repaired/ holds\n{}",
                    show(&out),
                    show(&repaired)
                )),
                Err(e) => failures.push(format!("{name}: the fix does not apply: {e}")),
            },
        }
    }
    failures
}

#[test]
fn every_fix_in_the_table_applies() {
    let failures = check_entries(ENTRIES);
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn ids_are_within_their_budget() {
    let count = ids::ALL.len();
    println!("diagnostic ids: {count} of {ID_BUDGET}");
    assert!(
        count <= ID_BUDGET,
        "{count} diagnostic ids exceed the budget of {ID_BUDGET} in diag/tables/diagnostics.toml; \
         merge ids that mean one thing, or raise the budget there with the reason"
    );
}

/// Another checkout can share this crate's build only while its generated source names no path.
#[test]
fn the_generated_catalogue_is_the_same_in_every_checkout() {
    // Written as in source, with a Windows path's backslashes doubled.
    let here = format!("{:?}", env!("CARGO_MANIFEST_DIR"));
    for generated in [
        include_str!(concat!(env!("OUT_DIR"), "/catalog.rs")),
        include_str!(concat!(env!("OUT_DIR"), "/ids.rs")),
    ] {
        assert!(!generated.contains(here.trim_matches('"')));
    }
}
