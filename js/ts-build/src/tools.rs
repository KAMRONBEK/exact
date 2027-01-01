//! Name the programs that a build runs, for its manifest and for the key of its product.
use crate::{cannot_start, missing_tools, BuildError, BuildMode, ToolDigest, ToolOutput};
use exact_native_cache::Cache;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path, process::Command, time::SystemTime};

/// Where a build that starts the programs itself finds what an earlier one learned about them. They
/// have tens of megabytes. A release reads each of them.
pub(crate) fn record(mode: BuildMode) -> Option<Cache> {
    (mode != BuildMode::Release).then(Cache::local).flatten()
}

/// Pass a `cache` only if `output` starts the program. Another runner's answer belongs to its caller.
pub(crate) fn digest(
    name: &str,
    binary: &Path,
    cache: Option<&Cache>,
    output: &ToolOutput<'_>,
) -> Result<ToolDigest, BuildError> {
    identify(name, binary, cache, SystemTime::now(), output)
}

fn identify(
    name: &str,
    binary: &Path,
    cache: Option<&Cache>,
    now: SystemTime,
    output: &ToolOutput<'_>,
) -> Result<ToolDigest, BuildError> {
    let ask = || {
        let out = output(Command::new(binary).arg("--version"))
            .map_err(|error| cannot_start(binary, error))?;
        let raw = String::from_utf8_lossy(&out.stdout);
        let version = raw.trim().trim_start_matches("Version ");
        if !out.status.success() || version.is_empty() {
            return Err(missing_tools(&format!(
                "cannot identify `{name}` at {}",
                binary.display()
            )));
        }
        Ok(version.to_owned())
    };
    let version = match cache.filter(|_| name != "bun" && !is_script(binary)) {
        Some(cache) => cache.fact(binary, "version", now, ask)?,
        None => ask()?,
    };
    Ok(ToolDigest {
        name: name.into(),
        version,
        sha256: sha256(binary, cache, now)?,
    })
}

/// A script can start another program, and so can a `bun` that a version manager installs. Their
/// own files do not tell which version answers.
fn is_script(binary: &Path) -> bool {
    let batch = |ext: &std::ffi::OsStr| ["bat", "cmd"].iter().any(|b| ext.eq_ignore_ascii_case(b));
    if binary.extension().is_some_and(batch) {
        return true;
    }
    let mut start = [0; 2];
    let read = fs::File::open(binary).and_then(|mut f| io::Read::read_exact(&mut f, &mut start));
    read.is_ok() && start == *b"#!"
}

/// The digest of a program's file, in hex.
pub(crate) fn sha256(path: &Path, cache: Option<&Cache>, now: SystemTime) -> io::Result<String> {
    let read = || {
        let mut hash = Sha256::new();
        io::copy(&mut fs::File::open(path)?, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()))
    };
    match cache {
        Some(cache) => cache.fact(path, "sha256", now, read),
        None => read(),
    }
}

#[cfg(all(test, unix))]
#[path = "tools_tests.rs"]
mod tests;
