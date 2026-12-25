//! `exact fmt`: Contract Slate v1 formatter (`LLP 1248` D1–D2).

use exact_diag::{ids, revision, Applicability, Diagnostic, FileEdit, Fix, Range, Replacement};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::io::ErrorKind::{InvalidData, NotFound};

pub fn run(request: &Request) -> Outcome {
    let target = request.target.as_deref().unwrap_or("app.contract");
    let path = request.cwd.join(target);
    let src = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            // Windows reports a folder as a refused permission.
            let wrong = path.is_dir() || matches!(e.kind(), NotFound | InvalidData);
            let id = [ids::FIX_IO_FAILED, ids::CLI_ARGUMENT_MALFORMED][wrong as usize];
            let why = super::fix::io_detail(&e);
            let (line, at) = super::target_at(request);
            let finding = Diagnostic::new(id, format!("cannot read `{target}`: {why}"))
                .range(line.token(at))
                .lost("No file was changed.");
            return Outcome::refused(vec![if wrong {
                finding
                    .expected("a Contract source file in UTF-8")
                    .fix(super::help::step("fmt", "See what `fmt` reads"))
            } else {
                let title = "Make the file readable, then run the command again";
                finding.fix(Fix::command(title, Applicability::None, line.argv))
            }]);
        }
    };
    let canonical = request.flag("canonical");
    let formatted = match contract::format_source_at(&path, &src, canonical, |_| Ok(())) {
        Ok(out) => out,
        Err(mut err) => {
            let mut finding = super::check::located(target, &src);
            let mut diag = finding(&err);
            if err.file.as_deref().is_some_and(|source| source != path) {
                diag.range = None;
            } else if let Some(range) = &diag.range {
                err.span.col = range.column as u32;
            }
            let mut out = Outcome::new(
                json!({ "file": target, "changed": false, "formatted": null }),
                err.to_string(),
            );
            out.findings.push(diag);
            return out;
        }
    };
    let changed = formatted != src;
    if request.flag("check") {
        let mut out = Outcome::new(
            json!({ "file": target, "changed": changed, "formatted": null }),
            if changed {
                format!("{target}: needs formatting")
            } else {
                format!("{target}: formatted")
            },
        );
        if changed {
            let flag = if canonical { " --canonical" } else { "" };
            let diag = Diagnostic::new(
                ids::FMT_UNFORMATTED,
                format!("`{target}` is not formatted; run `exact fmt{flag} {target}`"),
            )
            .range(Range::in_text(target, &src, 0, src.len()))
            .fix(Fix::edit(
                format!("Format `{target}`"),
                Applicability::MachineApplicable,
                vec![FileEdit {
                    file: target.to_string(),
                    revision: revision(src.as_bytes()),
                    replacements: vec![Replacement {
                        start: 0,
                        end: src.len(),
                        text: formatted,
                    }],
                }],
            ));
            out.findings.push(diag);
        }
        return out;
    }
    if request.flag("stdout") {
        return Outcome::new(
            json!({ "file": target, "changed": changed, "formatted": formatted }),
            formatted,
        );
    }
    if changed {
        if let Err(why) = super::fix::write_source(&path, &src, &formatted) {
            let mut argv = vec!["exact", "fmt", target, "--stdout"];
            argv.extend(canonical.then_some("--canonical"));
            let title = "Print the formatted source to write it yourself";
            return Outcome::refused(vec![Diagnostic::new(
                ids::FIX_IO_FAILED,
                format!("cannot write `{target}`: {why}"),
            )
            .lost("The file was not changed.")
            .fix(Fix::command(title, Applicability::None, argv))]);
        }
    }
    Outcome::new(
        json!({ "file": target, "changed": changed, "formatted": null }),
        if changed {
            format!("formatted {target}")
        } else {
            format!("{target}: unchanged")
        },
    )
}

#[cfg(test)]
#[path = "fmt_tests.rs"]
mod tests;
