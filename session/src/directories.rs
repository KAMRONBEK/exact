use super::digest;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

/// Keep serving through a short rename. An unreadable volume is no evidence of deletion.
pub fn folder_gone(path: &Path, missing_since: &mut Option<Instant>, now: Instant) -> bool {
    let missing = match path.metadata() {
        Ok(meta) => !meta.is_dir(),
        Err(error) => matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ),
    };
    if !missing {
        *missing_since = None;
        return false;
    }
    now.duration_since(*missing_since.get_or_insert(now)) >= Duration::from_secs(60)
}

/// The socket of the session kept under `dir`. A socket's path is at most 103 bytes on
/// Darwin (`sun_path`), so it is not under `dir`, which an app's path can make any length:
/// it is a short name in the user's temporary directory, drawn from `dir`'s canonical
/// path, so a second session, or a client, for the same directory derives the same name.
/// It is held while the session runs and removed when it ends.
pub fn socket(dir: &Path) -> PathBuf {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    socket_at(&dir)
}

pub(super) fn socket_at(dir: &Path) -> PathBuf {
    let name = digest(0, dir.as_os_str().as_encoded_bytes());
    std::env::temp_dir().join(format!("exact-sock-{name:016x}"))
}

/// The session's id for an app directory: one per app, variant and worktree.
pub fn id(app: &Path) -> io::Result<String> {
    let app = app.canonicalize()?.into_os_string().into_encoded_bytes();
    let variant = contract::variant().map(|name| format!("\0{name}"));
    let id = digest(0, &[app, variant.unwrap_or_default().into_bytes()].concat()) as u32;
    Ok(format!("{id:08x}"))
}

/// The session directory `<app>/.exact/<id>`.
pub fn default_dir(app: &Path) -> io::Result<PathBuf> {
    Ok(app.join(".exact").join(id(app)?))
}

pub(super) fn under_session_root(app: &Path, dir: &Path) -> bool {
    let root = app.join(".exact");
    dir.starts_with(&root) || root.canonicalize().is_ok_and(|root| dir.starts_with(root))
}

pub(super) fn ignore_session_root(root: &Path) -> io::Result<()> {
    use std::io::Write;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(".gitignore"))
    {
        Ok(mut file) => file.write_all(b"*\n"),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// Resolve an existing prefix before deriving the socket of a new directory.
pub(super) fn canonical_destination(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    for prefix in path.ancestors() {
        let mut resolved = match prefix.canonicalize() {
            Ok(resolved) => resolved,
            Err(error) if error.kind() == io::ErrorKind::NotFound && prefix.parent().is_some() => {
                continue;
            }
            Err(error) => return Err(error),
        };
        let suffix = path.strip_prefix(prefix).map_err(io::Error::other)?;
        for component in suffix.components() {
            match component {
                Component::ParentDir => {
                    resolved.pop();
                }
                component => resolved.push(component),
            }
        }
        return Ok(resolved);
    }
    Err(io::ErrorKind::NotFound.into())
}
