//! Compiler-owned mutable state. A lease protects inputs and outputs through final link.
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

fn lease(dir: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        File::open(dir)
    }
    #[cfg(not(unix))]
    {
        // Windows locks no file that is open only for appending.
        File::options()
            .read(true)
            .create(true)
            .append(true)
            .open(dir.join(".lease"))
    }
}

/// Lock `file` and write in `note` which process has it. A wait says who that is on stderr.
pub fn hold(file: &File, note: &Path) -> io::Result<()> {
    match file.try_lock() {
        Err(fs::TryLockError::WouldBlock) => {
            eprintln!("{}", waiting(note));
            file.lock()?;
        }
        taken => taken?,
    }
    sign(note)
}

fn sign(note: &Path) -> io::Result<()> {
    let app = std::env::current_dir().unwrap_or_default();
    let holder = format!(
        "process {} started in {}",
        std::process::id(),
        app.display()
    );
    fs::write(note, holder)
}

pub(crate) fn waiting(note: &Path) -> String {
    let holder = fs::read_to_string(note).unwrap_or_default();
    let holder = match holder.is_empty() {
        true => "another process",
        false => &holder,
    };
    let dir = note.parent().unwrap_or(note).display();
    format!("exact: waiting for {holder} to finish its build in {dir}")
}

/// Use an exclusive cache directory. Only digest-named children are eligible for eviction.
/// The key selects a working directory. The compiler still validates its complete graph.
pub fn workspace(root: &Path, key: [u8; 32], slots: usize) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(root)?;
    workspace_with_index(root, key, slots, lease(root)?)
}

/// Share the index lock with older builders that already own this workspace.
pub fn workspace_with_index(
    root: &Path,
    key: [u8; 32],
    slots: usize,
    index: File,
) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(root)?;
    let active = root.join(super::hex(key));
    loop {
        index.lock()?;
        fs::create_dir_all(&active)?;
        let guard = lease(&active)?;
        match guard.try_lock() {
            Ok(()) => {
                sign(&active.join(".used"))?;
                evict(root, &active, slots.max(1))?;
                return Ok((active, guard));
            }
            Err(fs::TryLockError::WouldBlock) => {
                // A waiter must never stall unrelated compilers. Reopen under the index
                // lock because eviction can detach this directory while the waiter sleeps.
                index.unlock()?;
                eprintln!("{}", waiting(&active.join(".used")));
                guard.lock()?;
            }
            Err(fs::TryLockError::Error(err)) => return Err(err),
        }
    }
}

fn evict(root: &Path, active: &Path, slots: usize) -> io::Result<()> {
    let mut cold = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        if entry.path() != active
            && entry.file_type()?.is_dir()
            && name.len() == 64
            && name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)
        {
            let path = entry.path();
            let stamp = fs::metadata(path.join(".used")).or_else(|_| entry.metadata())?;
            cold.push((stamp.modified()?, path));
        }
    }
    cold.sort_unstable();
    let excess = cold.len().saturating_sub(slots - 1);
    for (_, dir) in cold.into_iter().take(excess) {
        let guard = lease(&dir)?;
        if guard.try_lock().is_ok() {
            #[cfg(not(unix))]
            drop(guard);
            fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}
