//! Checked token edits shared by development hosts and the command's journaled writer.
use crate::{Diagnostic, EditNames, Edited, Vocab};
use std::io::Write;
use std::path::Path;

/// A checked file edit, its inverse, and its unified diff.
#[derive(Debug)]
pub struct FileEdit {
    /// The new text and its byte-preserving inverse.
    pub edited: Edited,
    /// The changed lines in one unified hunk.
    pub diff: String,
}
impl FileEdit {
    /// Removed and added lines, without the unified diff's headers.
    pub fn changed_lines(&self) -> Vec<String> {
        self.diff
            .lines()
            .filter(|l| {
                (l.starts_with('-') && !l.starts_with("---"))
                    || (l.starts_with('+') && !l.starts_with("+++"))
            })
            .map(String::from)
            .collect()
    }
}

/// A file, design, or host transaction refusal.
#[derive(Debug)]
pub enum FileError<E> {
    /// The source file could not be read.
    File(String),
    /// The design checker refused the edit.
    Design(Vec<Diagnostic>),
    /// The host refused or could not publish the checked edit.
    Host(E),
}

/// Check an edit of the token or dial `name` in the design text `before`.
pub fn set_token_text(
    before: &str,
    name: &str,
    value: &str,
    vocab: &Vocab,
    params: &crate::params::Params,
) -> Result<Edited, Vec<Diagnostic>> {
    let op = EditNames::parse(before, vocab)?.resolve(name)?.set(value)?;
    crate::apply_all_with(before, &[op], vocab, params)
}

/// Read and check a token edit, then hand the preimage and checked edit to the
/// host's transaction. The command keeps its multi-file journal in that callback.
pub fn set_token_file_with<E>(
    path: &Path,
    name: &str,
    value: &str,
    vocab: &Vocab,
    params: &crate::params::Params,
    publish: impl FnOnce(&str, &FileEdit) -> Result<(), E>,
) -> Result<FileEdit, FileError<E>> {
    let before = std::fs::read_to_string(path)
        .map_err(|e| FileError::File(format!("{}: {e}; read a design file", path.display())))?;
    let edited = set_token_text(&before, name, value, vocab, params).map_err(FileError::Design)?;
    let diff = if edited.text == before {
        String::new()
    } else {
        crate::session::file_diff(&path.to_string_lossy(), &before, &edited.text)
    };
    let edit = FileEdit { edited, diff };
    publish(&before, &edit).map_err(FileError::Host)?;
    Ok(edit)
}

/// Apply a token to one file after the host accepts the candidate app. A refused
/// check touches no file; a concurrent edit is refused before the atomic rename.
pub fn set_token_file(
    path: &Path,
    name: &str,
    value: &str,
    vocab: &Vocab,
    check: impl FnOnce(&str) -> Result<(), String>,
) -> Result<FileEdit, String> {
    set_token_file_with(
        path,
        name,
        value,
        vocab,
        &crate::params::NONE,
        |before, edit| {
            check(&edit.edited.text)?;
            write_file(path, before, &edit.edited.text)
        },
    )
    .map_err(|e| format!("{e:?}"))
}

/// Publish checked text only while the file still has the preimage. The same
/// primitive can publish an inverse returned by the checked edit operations.
pub fn write_file(path: &Path, before: &str, after: &str) -> Result<(), String> {
    let fail = |e| format!("{}: {e}; read the file and retry the edit", path.display());
    let metadata = std::fs::symlink_metadata(path).map_err(|e| fail(e.to_string()))?;
    if !metadata.is_file() {
        return Err(fail("edit a regular design file".into()));
    }
    if before == after {
        return if std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))? == before {
            Ok(())
        } else {
            Err(fail("the design changed while the edit was checked".into()))
        };
    }
    let temporary = path.with_extension("forma.edit");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| fail(format!("{}: {e}", temporary.display())))?;
    let result = (|| {
        file.set_permissions(metadata.permissions())?;
        file.write_all(after.as_bytes())?;
        file.sync_all()?;
        if std::fs::read_to_string(path)? != before {
            return Err(std::io::Error::other(
                "the design changed while the edit was checked",
            ));
        }
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(|e| fail(e.to_string()))
}
