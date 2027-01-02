//! Cargo diagnostics, build inputs and path remapping shared by native hosts.
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

/// Keep rustc's report on stderr and return the errors whose primary span
/// the builder can trace to an app source.
pub fn compiler_errors(messages: &str, source: impl Fn(&str) -> Option<PathBuf>) -> Option<String> {
    let mut errors = Vec::new();
    for record in records(messages, "compiler-message") {
        let message = &record["message"];
        if let Some(rendered) = message["rendered"].as_str() {
            eprint!("{rendered}");
        }
        if message["level"] != "error" {
            continue;
        }
        let spans = message["spans"].as_array().into_iter().flatten();
        for span in spans.filter(|s| s["is_primary"] == true) {
            if let Some(file) = span["file_name"].as_str().and_then(&source) {
                let (line, column) = (&span["line_start"], &span["column_start"]);
                let detail = message["message"].as_str().unwrap_or_default();
                errors.push(format!(
                    "{}:{line}:{column}: error: {detail}",
                    file.display()
                ));
            }
        }
    }
    (!errors.is_empty()).then(|| errors.join("\n"))
}

fn records<'a>(messages: &'a str, reason: &'static str) -> impl Iterator<Item = Value> + 'a {
    messages
        .lines()
        .filter(move |line| line.contains(reason))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(move |row| row["reason"] == reason)
}

/// Cargo's encoded flags for source locations in a program or a provider.
/// Rust takes the last matching prefix. Order parents before their children
/// and prefer the caller's source name when two roots coincide.
pub fn remap_paths(
    workspace: &Path,
    variables: &BTreeMap<OsString, OsString>,
    roots: impl IntoIterator<Item = (PathBuf, &'static str)>,
) -> String {
    let mut folders = BTreeMap::new();
    let home = user_home(variables).map(|path| (path, "~"));
    let cache = cargo_home(workspace, variables).map(|path| (path, "cargo"));
    for (path, name) in home.into_iter().chain(cache).chain(roots) {
        if let Ok(real) = dunce::canonicalize(&path) {
            folders.insert(real, name);
        }
        folders.insert(path, name);
    }
    folders
        .into_iter()
        .map(|(path, name)| format!("--remap-path-prefix={}={name}", path.display()))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

pub fn cargo_home(workspace: &Path, env: &BTreeMap<OsString, OsString>) -> Option<PathBuf> {
    env.get(OsStr::new("CARGO_HOME"))
        .map(PathBuf::from)
        .or_else(|| user_home(env).map(|p| p.join(".cargo")))
        .map(|path| workspace.join(path))
}

fn user_home(env: &BTreeMap<OsString, OsString>) -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env.get(OsStr::new(name)).map(PathBuf::from)
}

/// The variables that a program on Windows needs, and those of a developer prompt, which name the
/// C++ compiler, the linker and their libraries.
const WINDOWS: [&str; 26] = [
    "APPDATA",
    "COMSPEC",
    "INCLUDE",
    "LIB",
    "LIBPATH",
    "LOCALAPPDATA",
    "NUMBER_OF_PROCESSORS",
    "PATH",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "VCINSTALLDIR",
    "VCTOOLSINSTALLDIR",
    "VCTOOLSVERSION",
    "VSCMD_ARG_TGT_ARCH",
    "WINDIR",
    "WINDOWSSDKDIR",
    "WINDOWSSDKVERSION",
];

/// The developer's variables that Cargo gets: those that find its programs, its caches or the
/// network, or that style its output. The release covers files alone, so the app's crates see no
/// other.
pub fn variables(
    all: impl Iterator<Item = (OsString, OsString)>,
    windows: bool,
) -> BTreeMap<OsString, OsString> {
    // Windows finds a name in any case, and lists it as somebody wrote it.
    let named = |(name, value): (OsString, _)| match windows {
        true => (name.to_ascii_uppercase(), value),
        false => (name, value),
    };
    let passes = |name: &str| passes(name) || windows && WINDOWS.contains(&name);
    all.map(named)
        .filter(|(name, _)| name.to_str().is_some_and(passes))
        .collect()
}

fn passes(name: &str) -> bool {
    let names = [
        "CARGO_BUILD_JOBS",
        "CARGO_HOME",
        "DEVELOPER_DIR",
        "GIT_ASKPASS",
        "HOME",
        "NO_COLOR",
        "PATH",
        "SSH_AUTH_SOCK",
        "TERM",
        "TMPDIR",
    ];
    let groups = [
        "CARGO_HTTP_",
        "CARGO_NET_",
        "CARGO_REGISTR",
        "CARGO_TERM_",
        "GIT_CONFIG",
        "GIT_SSH",
        "RUSTUP_",
        "SSL_CERT_",
    ];
    // This one would replace the toolchain file, which the release covers.
    name != "RUSTUP_TOOLCHAIN"
        && (names.contains(&name)
            || groups.iter().any(|group| name.starts_with(group))
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "http_proxy" | "https_proxy" | "all_proxy" | "no_proxy"
            ))
}

/// The paths after the first colon of Cargo's record, which escapes a space.
pub fn recorded(text: &str) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .flat_map(|(_, paths)| {
            let mut found = vec![String::new()];
            let mut chars = paths.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if chars.peek() == Some(&' ') => {
                        chars.next();
                        found.last_mut().unwrap().push(' ');
                    }
                    ' ' => found.push(String::new()),
                    c => found.last_mut().unwrap().push(c),
                }
            }
            found
        })
        .map(PathBuf::from)
}
