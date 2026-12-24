//! Formatting with the compiler's import scope.

use crate::{app_root, cx::CompileCx, sources, CompileError};
use contract_syntax::fmt::{format_canonical, format_checked, format_scoped};
use contract_syntax::{parse_source_partial_raw, File};
use std::path::Path;

/// Format an authored file. Styles unresolved by the standalone formatter
/// are checked against the file's imports before and after formatting.
pub fn format_source_at(
    path: &Path,
    src: &str,
    canonical: bool,
    check: impl Fn(&File) -> Result<(), CompileError>,
) -> Result<String, CompileError> {
    format_in(&mut CompileCx::empty(), path, src, canonical, check)
}

impl crate::CompileSession {
    /// Resolve imported styles against the same buffers as the editor check.
    pub fn format_source(&mut self, path: &Path, src: &str) -> Result<String, CompileError> {
        self.with_cx(|cx| format_in(cx, path, src, false, |_| Ok(())))
    }
}

fn format_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    canonical: bool,
    check: impl Fn(&File) -> Result<(), CompileError>,
) -> Result<String, CompileError> {
    let standalone = if canonical {
        format_canonical(src).map_err(CompileError::from)
    } else {
        format_checked(src, &check)
    };
    let Err(error) = &standalone else {
        return standalone;
    };
    if error.id != "syntax-unknown-style" {
        return standalone;
    }
    let Ok(raw) = parse_source_partial_raw(src, 0) else {
        return standalone;
    };
    if raw.uses.is_empty() && raw.components.iter().all(|c| c.members.lines.is_empty()) {
        return standalone;
    }
    let root = app_root(path).map_err(first)?;
    format_scoped(src, canonical, |text| {
        let (file, _) = sources::load_in(cx, path, text, &root).map_err(first)?;
        if !canonical {
            check(&file)?;
        }
        Ok(())
    })
}

fn first(mut errors: Vec<CompileError>) -> CompileError {
    errors.remove(0)
}
