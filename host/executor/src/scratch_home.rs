//! A drive's temporary home when it supplies no `--home` (LLP 1133.007 §7).
use std::io;
#[cfg(windows)]
use std::io::Write;
use std::path::{Path, PathBuf};

const CREATE_ATTEMPTS: usize = 16;
const NONCE_MASK: u64 = (1 << 52) - 1;

fn leaf_name(pid: u32, nonce: u64) -> String {
    let nonce = nonce & NONCE_MASK;
    // Keep the basename no longer than `exact-agent-home-<pid>` so a
    // Unix socket bound under the home keeps the same `sun_path` budget.
    let leaf = format!("eh-{pid}-{nonce:013x}");
    debug_assert_eq!(
        leaf.len(),
        "exact-agent-home-".len() + pid.to_string().len()
    );
    leaf
}

fn create_in(
    temp: &Path,
    pid: u32,
    mut nonce: impl FnMut() -> io::Result<u64>,
) -> Result<PathBuf, (io::Error, Option<PathBuf>)> {
    if let Err(error) = std::fs::create_dir_all(temp) {
        let uncreated = cfg!(unix)
            .then(|| nonce().ok().map(|n| temp.join(leaf_name(pid, n))))
            .flatten()
            .filter(|path| path.symlink_metadata().is_err());
        return Err((error, uncreated));
    }
    // On Windows, resolve junctions in the temporary directory once before
    // exclusive creation so cleanup removes only what this drive created. On
    // Unix, keep `temp` unexpanded so short symlink aliases stay within
    // `sun_path` and `PATH_MAX`.
    #[cfg(windows)]
    let parent = std::fs::canonicalize(temp).map_err(|error| (error, None))?;
    #[cfg(not(windows))]
    let parent = temp.to_path_buf();
    for _ in 0..CREATE_ATTEMPTS {
        let nonce = nonce().map_err(|error| (error, None))?;
        let path = parent.join(leaf_name(pid, nonce));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                let uncreated = (cfg!(unix) && path.symlink_metadata().is_err()).then_some(path);
                return Err((error, uncreated));
            }
        }
    }
    Err((
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("all {CREATE_ATTEMPTS} candidate names already exist in {parent:?}"),
        ),
        None,
    ))
}

fn random_nonce() -> io::Result<u64> {
    let mut bytes = [0; 8];
    ibex2::stdlib::crypto::get_random_values(&mut bytes)
        .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(u64::from_le_bytes(bytes))
}

#[cfg(unix)]
fn home_cell() -> &'static Result<PathBuf, (io::Error, Option<PathBuf>)> {
    static HOME: std::sync::OnceLock<Result<PathBuf, (io::Error, Option<PathBuf>)>> =
        std::sync::OnceLock::new();

    fn remove_at_exit() {
        if let Some(Ok(path)) = HOME.get() {
            // Silent best effort at exit: writing to a closed stderr pipe on
            // macOS Swift hosts raises SIGPIPE under SIG_DFL.
            let _ = std::fs::remove_dir_all(path);
        }
    }

    HOME.get_or_init(|| {
        let path = create_in(&std::env::temp_dir(), std::process::id(), random_nonce)?;
        ibex2::process::wait_at_exit(remove_at_exit);
        Ok(path)
    })
}

#[cfg(unix)]
pub(super) fn get() -> io::Result<PathBuf> {
    match home_cell() {
        Ok(path) => Ok(path.clone()),
        Err((error, _)) => Err(ibex2::stdlib::fs::copy_io_error(error)),
    }
}

#[cfg(unix)]
pub(super) fn roots_home() -> (Option<PathBuf>, Option<io::Error>) {
    match home_cell() {
        Ok(path) => (Some(path.clone()), None),
        Err((error, uncreated)) => (
            uncreated.clone(),
            Some(ibex2::stdlib::fs::copy_io_error(error)),
        ),
    }
}

#[cfg(windows)]
pub(super) struct ScratchHome {
    path: PathBuf,
}

#[cfg(windows)]
impl ScratchHome {
    pub(super) fn new(temp: &Path) -> io::Result<Self> {
        Ok(Self {
            path: create_in(temp, std::process::id(), random_nonce).map_err(|(error, _)| error)?,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(windows)]
impl Drop for ScratchHome {
    fn drop(&mut self) {
        // `std::fs::remove_dir_all` walks by handle without following links
        // and deletes read-only files where the volume supports POSIX delete.
        // https://doc.rust-lang.org/std/fs/fn.remove_dir_all.html#platform-specific-behavior
        match std::fs::remove_dir_all(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                let _ = writeln!(
                    io::stderr(),
                    "exact: cannot remove agent scratch home {:?}: {error}",
                    self.path
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "scratch_home_tests.rs"]
mod tests;
