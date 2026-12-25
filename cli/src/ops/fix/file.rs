//! One file's outcome. Each step can end the file with a named reason; the
//! file is all or nothing, so its edits apply together or none does.

use std::fs::Metadata;
use std::io;
use std::path::Path;

use exact_diag::{ids, plan_file, EditError, FileEdit, Id};

use super::model::{Outcome, Reason, Written};
use super::replace::{self, Failure};

fn skipped(id: Id, detail: impl Into<String>) -> Outcome {
    Outcome::Skipped(Reason {
        id,
        detail: detail.into(),
    })
}

fn failed(error: &io::Error) -> Outcome {
    Outcome::Failed(Reason {
        id: ids::FIX_IO_FAILED,
        detail: io_detail(error),
    })
}

pub fn io_detail(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "there is no file at this path".to_string(),
        kind => kind.to_string(),
    }
}

/// What the entry is when it is not a regular file, from its metadata alone.
fn not_regular(meta: &Metadata) -> Option<&'static str> {
    let t = meta.file_type();
    if t.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if t.is_fifo() {
            return Some("a FIFO");
        }
        if t.is_socket() {
            return Some("a socket");
        }
        if t.is_block_device() || t.is_char_device() {
            return Some("a device");
        }
    }
    Some(if t.is_dir() {
        "a directory"
    } else if t.is_symlink() {
        "a symbolic link that resolves to nothing"
    } else {
        "not a regular file"
    })
}

/// A file's edits failed their checks: a stale revision, or edits that do
/// not fit or overlap.
fn edits_refused(errors: Vec<EditError>) -> Outcome {
    let mut details = Vec::new();
    for error in errors {
        match error {
            EditError::Stale { actual, .. } => return skipped(ids::FIX_STALE_REVISION, actual),
            EditError::OutOfRange {
                start, end, len, ..
            } => details.push(format!(
                "{start}..{end} is outside 0..{len} or splits a character"
            )),
            EditError::Overlap { first, second, .. } => details.push(format!(
                "{}..{} and {}..{} overlap",
                first.0, first.1, second.0, second.1
            )),
            EditError::Unreadable { error, .. } => details.push(error),
        }
    }
    skipped(ids::FIX_EDIT_INVALID, details.join("; "))
}

/// Decides the file at `path` (resolved) for `edits`, which are all its
/// machine-applicable edits. The type of the entry is read from its
/// metadata, so a FIFO or a device is never opened.
pub fn decide(path: &Path, edits: &[&FileEdit], dry_run: bool) -> Outcome {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) => return skipped(ids::FIX_IO_FAILED, io_detail(&e)),
    };
    if let Some(what) = not_regular(&meta) {
        return skipped(ids::FIX_IO_FAILED, format!("it is {what}"));
    }
    if let Some(why) = replace::linked(&meta) {
        return skipped(ids::FIX_IO_FAILED, why);
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return failed(&e),
    };
    let planned = match plan_file(&path.display().to_string(), &bytes, edits) {
        Ok(planned) => planned,
        Err(errors) => return edits_refused(errors),
    };
    let written = Written {
        revision: planned.after.clone(),
        bytes: planned.bytes.len() as u64,
    };
    let finish = if dry_run {
        replace::rehearse
    } else {
        replace::rename
    };
    match replace::replace(path, &meta, &planned.before, &planned.bytes, finish) {
        Ok(()) if dry_run => Outcome::WouldApply(written),
        Ok(()) => Outcome::Applied(written),
        Err(Failure::Stale(now)) => skipped(ids::FIX_STALE_REVISION, now),
        Err(Failure::Io(e)) => failed(&e),
    }
}

/// Replaces the source a command read as `before`, for a verb other than
/// `fix`, under the same rules, or says why not. A symbolic link stays, and
/// its target changes.
pub fn write_source(path: &Path, before: &str, after: &str) -> Result<(), String> {
    let path = std::fs::canonicalize(path).map_err(|e| io_detail(&e))?;
    let meta = std::fs::symlink_metadata(&path).map_err(|e| io_detail(&e))?;
    if let Some(why) = replace::linked(&meta) {
        return Err(why);
    }
    let before = exact_diag::revision(before.as_bytes());
    replace::replace(&path, &meta, &before, after.as_bytes(), replace::rename).map_err(
        |e| match e {
            Failure::Stale(_) => "it changed after it was read".into(),
            Failure::Io(e) => io_detail(&e),
        },
    )
}
