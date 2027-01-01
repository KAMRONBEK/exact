//! The directories of the runs of `exact dev`, and the site that a web run leaves for the next
//! one (LLP 1199 D4). A start with the same inputs serves that site at once, while the first
//! build confirms it.

use super::watch;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) type Policies = Option<Box<BTreeMap<String, String>>>;

/// Keep the policy across restarts. The preview listener supplies the editor's
/// current address when it sends a document.
pub(super) fn document_policies(site: &Path, result: &serde_json::Value) -> Policies {
    let files = result["files"].as_array()?;
    if !files.iter().any(|f| {
        f["file"].as_str().is_some_and(|p| {
            p.starts_with("assets/call.")
                || p.starts_with("exact-preview.") && exact_static_web::needs_dev_origin(site)
        })
    }) {
        return None;
    }
    let mut policies = BTreeMap::new();
    let views = fs::read(site.join("sdui-csp.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_default();
    for rows in [
        &result["head_policies"],
        &result["reader_policies"],
        &result["regions"]["policies"],
        &views["policies"],
    ] {
        if let Some(rows) = rows.as_object() {
            for (name, policy) in rows {
                policies.insert(name.clone(), policy.as_str()?.to_owned());
            }
        }
    }
    Some(Box::new(policies))
}

const RECORD: &str = "site.json";

/// Files of the app that the directory walk leaves out because of their names.
const SETTINGS: [&str; 2] = [".env", ".env.local"];

#[derive(serde::Deserialize, serde::Serialize)]
struct Record {
    /// The site's directory, beside this record.
    site: String,
    inputs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    policies: Policies,
    /// What the build looked up, inside the app and elsewhere.
    lookups: BTreeSet<PathBuf>,
}

pub(super) fn run_id() -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}-{now_ms}", std::process::id())
}

/// The directories of ended runs, the latest first.
pub(super) fn ended(root: &Path) -> Vec<PathBuf> {
    let mut runs = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let run = name.to_str().and_then(|name| name.strip_prefix("run-"));
        let Some((pid, at)) = run.and_then(|run| run.split_once('-')) else {
            continue;
        };
        let (Ok(pid), Ok(at)) = (pid.parse(), at.parse::<u64>()) else {
            continue;
        };
        if pid != std::process::id() && !pid_alive(pid) {
            runs.push((at, entry.path()));
        }
    }
    runs.sort_unstable();
    runs.into_iter().rev().map(|(_, path)| path).collect()
}

pub(super) fn prune(root: &Path) {
    for run in ended(root) {
        let _ = fs::remove_dir_all(run);
    }
}

pub(super) fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        let listed = Command::new("tasklist")
            .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {pid}")])
            .output();
        // Keep the folder when nobody can say.
        listed.map_or(true, |o| {
            String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\""))
        })
    }
}

/// Name the shown site for the next start. A site whose inputs changed since `started` is not
/// kept, because nobody can say which of their contents it shows.
pub(super) fn keep(
    app: &Path,
    run: &Path,
    site: &Path,
    release: bool,
    lookups: &[PathBuf],
    started: SystemTime,
    policies: Policies,
) {
    // A failure costs the next start only its head start.
    let _ = fs::remove_file(run.join(RECORD));
    let root = app.canonicalize().unwrap_or_else(|_| app.to_owned());
    let lookups = watch::unwalked(&root, None, lookups.iter().cloned());
    let lookups: BTreeSet<_> = lookups.into_iter().collect();
    let Some(inputs) = inputs(app, release, &lookups, Some(started), std::env::vars_os()) else {
        return;
    };
    let Some(site) = site.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let site = site.to_owned();
    let _ = write(
        run,
        &Record {
            site,
            inputs,
            policies,
            lookups,
        },
    );
}

fn write(run: &Path, record: &Record) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(run)?;
    file.write_all(&serde_json::to_vec(record)?)?;
    file.persist(run.join(RECORD))?;
    Ok(())
}

/// Move the site of an ended run into `run` if its inputs are as they were.
pub(super) fn take(
    app: &Path,
    ended: &[PathBuf],
    run: &Path,
    release: bool,
) -> Option<(PathBuf, Policies)> {
    ended.iter().find_map(|old| {
        let mut record: Record = serde_json::from_slice(&fs::read(old.join(RECORD)).ok()?).ok()?;
        if inputs(app, release, &record.lookups, None, std::env::vars_os())? != record.inputs {
            return None;
        }
        // Builds count from one, so no later one takes this name.
        let site = run.join("gen-0");
        fs::rename(old.join(Path::new(&record.site).file_name()?), &site).ok()?;
        // This run can end before its first build does.
        record.site = "gen-0".into();
        let _ = write(run, &record);
        Some((site, record.policies))
    })
}

/// A digest of what decides a site: this program, its options and environment, and the stamps of
/// the app's files and of `lookups`. `None` if a file changed at `before` or later.
fn inputs(
    app: &Path,
    release: bool,
    lookups: &BTreeSet<PathBuf>,
    before: Option<SystemTime>,
    environment: impl Iterator<Item = (OsString, OsString)>,
) -> Option<String> {
    let mut paths = watch::files(app);
    paths.extend(SETTINGS.map(|name| app.join(name)));
    paths.extend(std::env::current_exe());
    paths.extend(lookups.iter().cloned());
    let mut hash = Sha256::new();
    let mut add = |part: &[u8]| {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    };
    add(&[release.into()]);
    let mut words = BTreeSet::new();
    for path in &paths {
        add(path.as_os_str().as_encoded_bytes());
        let Ok(meta) = fs::metadata(path) else {
            add(b"absent");
            continue;
        };
        let directory = meta.is_dir();
        let changed = watch::changed(&meta);
        let (size, modified, (device, file)) = watch::stamp(path, meta, true);
        add(&device.to_le_bytes());
        add(&file.to_le_bytes());
        if directory {
            // A build cache beside the sources changes the time of a directory.
            add(b"directory");
            continue;
        }
        add(&size.to_le_bytes());
        for time in std::iter::once(modified?).chain(changed) {
            if before.is_some_and(|before| time >= before) {
                return None;
            }
            let since = time.duration_since(UNIX_EPOCH).ok()?;
            add(&since.as_nanos().to_le_bytes());
        }
        // Settings are declared in app.json and named in Contract.
        if path.ends_with("app.json") || path.extension().is_some_and(|e| e == "contract") {
            let text = fs::read_to_string(path).ok()?;
            let name = |c: char| !c.is_ascii_alphanumeric() && c != '_';
            let upper = |word: &&str| word.starts_with(|c: char| c.is_ascii_uppercase());
            words.extend(text.split(name).filter(upper).map(str::to_owned));
        }
    }
    let environment: BTreeMap<_, _> = environment
        .filter(|(name, _)| {
            name.to_str()
                .is_some_and(|name| name.starts_with("EXACT_") || words.contains(name))
        })
        .collect();
    for (name, value) in &environment {
        add(name.as_encoded_bytes());
        add(value.as_encoded_bytes());
    }
    Some(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
