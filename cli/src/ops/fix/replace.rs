//! Replacing one file atomically, which the `fix` row's `per-file`
//! cancellation promises: interrupted at any point, the file holds its old
//! content or its new content, whole. There is no promise across files.
//!
//! The new content is written into a copy of the original, at a sibling name
//! this process creates exclusively, so nothing already there is reused.
//! `std::fs::copy` carries the mode, ACLs and extended attributes on macOS and
//! the mode elsewhere; on Unix the owner is kept when the process may set it.
//! Immediately before the rename the file is read again, and it is replaced
//! only if it still has the revision its edits were computed from. The copy
//! is removed on every path out but the rename.

use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Why a file was not replaced. In every case the file is unchanged.
#[derive(Debug)]
pub enum Failure {
    /// It changed after its edits were computed; this is its revision now.
    Stale(String),
    /// Copying, writing, re-reading or renaming failed.
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Failure {
        Failure::Io(e)
    }
}

/// The copy this invocation made, removed when dropped unless renamed.
struct Temp(Option<PathBuf>);

impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Creates an empty sibling of `path` that did not exist.
fn reserve(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for n in 0..1000 {
        let file = format!(".{name}.exact-fix.{}.{n}", std::process::id());
        let candidate = path.with_file_name(file);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "every temporary name beside it is taken",
    ))
}

/// Gives the copy the original's owner when the process may; otherwise the
/// copy keeps the process's owner and the original's mode.
#[cfg(unix)]
fn keep_owner(copy: &Path, meta: &Metadata) {
    use std::os::unix::fs::MetadataExt;
    let _ = std::os::unix::fs::lchown(copy, Some(meta.uid()), Some(meta.gid()));
}

#[cfg(not(unix))]
fn keep_owner(_: &Path, _: &Metadata) {}

/// Opens the copy for writing, emptied, even when the original's mode does
/// not let its owner write.
fn open_writable(copy: &Path, meta: &Metadata) -> io::Result<File> {
    let mut writable = meta.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        writable.set_mode(writable.mode() | 0o200);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    writable.set_readonly(false);
    std::fs::set_permissions(copy, writable)?;
    OpenOptions::new().write(true).truncate(true).open(copy)
}

/// Why replacing the file would part it from another name it has.
/// Windows: the standard library does not give the link count; no check.
pub fn linked(_meta: &Metadata) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let links = _meta.nlink();
        if links > 1 {
            return Some(format!(
                "it has {links} hard links, and replacing it would part them"
            ));
        }
    }
    None
}

/// Renames a file over another: the last step of a real run.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

/// The last step of a dry run: removes the copy, and renames nothing.
pub fn rehearse(copy: &Path, _: &Path) -> io::Result<()> {
    std::fs::remove_file(copy)
}

/// Replaces the regular file at `path`, whose metadata is `meta` and which
/// must still have revision `before`, with `bytes`, and ends with `finish`
/// (the copy, the file): see the module's description. With [`rehearse`],
/// every step but the rename runs.
pub fn replace(
    path: &Path,
    meta: &Metadata,
    before: &str,
    bytes: &[u8],
    finish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), Failure> {
    let copy = reserve(path)?;
    let mut temp = Temp(Some(copy.clone()));
    std::fs::copy(path, &copy)?;
    keep_owner(&copy, meta);
    let mut out = open_writable(&copy, meta)?;
    out.write_all(bytes)?;
    // After the owner, which clears set-id bits when it changes.
    out.set_permissions(meta.permissions())?;
    out.sync_all()?;
    drop(out);
    let now = exact_diag::revision(&std::fs::read(path)?);
    if now != before {
        return Err(Failure::Stale(now));
    }
    finish(&copy, path)?;
    temp.0 = None;
    Ok(())
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
