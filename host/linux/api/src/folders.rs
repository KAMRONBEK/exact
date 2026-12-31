//! Canonical desktop per-app directory rules shared by presenters, HTTP state, secrets, files,
//! and CLI tooling.

use std::path::{Path, PathBuf};

/// The folder for an installed app or development session below the Exact data root.
#[inline(always)]
pub fn app_dir(root: &Path, id: &str, dev: bool) -> PathBuf {
    let mut dir = root.to_path_buf();
    dir.push(if dev { "dev" } else { "apps" });
    dir.push(id);
    dir
}

/// Exact's folder below the XDG directory named by `var`, or below `home` inside `$HOME`.
pub fn xdg_root(var: &str, home: &str) -> Result<PathBuf, String> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute(var).or_else(|| Some(absolute("HOME")?.join(home)));
    let base = base.ok_or_else(|| format!("set HOME or {var} to an absolute path"))?;
    Ok(base.join("exact"))
}

/// Canonical per-app data directory across Linux, Windows, and macOS desktop hosts using
/// [`app_dir`].
pub fn desktop_app_dir(id: &str, dev: bool) -> PathBuf {
    #[cfg(target_os = "linux")]
    let root = xdg_root("XDG_DATA_HOME", ".local/share")
        .unwrap_or_else(|_| std::env::temp_dir().join("exact"));
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join("AppData").join("Local"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("Exact");
    #[cfg(not(any(target_os = "linux", windows)))]
    let root = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|h| h.join("Library").join("Application Support").join("Exact"))
        .unwrap_or_else(|| std::env::temp_dir().join("exact"));
    app_dir(&root, id, dev)
}
