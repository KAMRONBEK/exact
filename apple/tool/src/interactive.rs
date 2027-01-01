//! Human interactive iOS Simulator discovery, selection, persistence, and launch (LLP 1199 D2).
//! Kept separate from `simulator::SimulatorPin` and `session/ios/src/pool.rs` so deterministic
//! test/verification pools and human simulator targets never interfere.

use crate::{build::resident::Publication, simulator, Failure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
    process::{Child, Command, Stdio},
};

mod watch;
pub use watch::WatchApp;

const MIN_IOS_MAJOR: u32 = 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanSimulator {
    pub udid: String,
    pub name: String,
    pub runtime: String,
    pub state: String,
    pub device_type: String,
}

impl HumanSimulator {
    pub fn is_booted(&self) -> bool {
        self.state == "Booted"
    }

    pub fn is_iphone(&self) -> bool {
        self.device_type.contains("iPhone") || self.name.starts_with("iPhone")
    }

    pub fn os_label(&self) -> String {
        match parse_ios_version(&self.runtime) {
            Some((maj, min, 0)) => format!("iOS {maj}.{min}"),
            Some((maj, min, patch)) => format!("iOS {maj}.{min}.{patch}"),
            None => self.runtime.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Chosen {
        device: HumanSimulator,
        matched_by_substring: bool,
    },
    Ambiguous(Vec<HumanSimulator>),
    NotFound(String),
}

/// Parse `com.apple.CoreSimulator.SimRuntime.iOS-M-N[-P]` into an integer version tuple.
pub fn parse_ios_version(runtime: &str) -> Option<(u32, u32, u32)> {
    let tail = runtime.split("SimRuntime.iOS-").nth(1)?;
    let mut parts = tail.split('-');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

fn version_key(runtime: &str) -> (u32, u32, u32) {
    parse_ios_version(runtime).unwrap_or((0, 0, 0))
}

fn cmp_human(
    a: &HumanSimulator,
    b: &HumanSimulator,
    remembered: Option<&str>,
) -> std::cmp::Ordering {
    b.is_booted()
        .cmp(&a.is_booted())
        .then_with(|| {
            (remembered == Some(b.udid.as_str())).cmp(&(remembered == Some(a.udid.as_str())))
        })
        .then_with(|| version_key(&b.runtime).cmp(&version_key(&a.runtime)))
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.udid.cmp(&b.udid))
}

/// Sort candidates for interactive display: booted first, then remembered, then newest iOS, then name.
pub fn sort_candidates(
    candidates: &[HumanSimulator],
    remembered: Option<&str>,
) -> Vec<HumanSimulator> {
    let mut out = candidates.to_vec();
    out.sort_by(|a, b| cmp_human(a, b, remembered));
    out
}

#[derive(Deserialize)]
struct SimctlInventory<'a> {
    #[serde(borrow, default)]
    devices: Option<HashMap<Cow<'a, str>, Vec<SimctlRow<'a>>>>,
}

#[derive(Deserialize)]
struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

#[derive(Deserialize)]
struct SimctlRow<'a> {
    #[serde(borrow, default)]
    udid: Option<Text<'a>>,
    #[serde(borrow, default)]
    name: Option<Text<'a>>,
    #[serde(borrow, default)]
    state: Option<Text<'a>>,
    #[serde(rename = "deviceTypeIdentifier", borrow, default)]
    device_type: Option<Text<'a>>,
    #[serde(rename = "isAvailable", default)]
    is_available: Option<bool>,
}

/// Parse `xcrun simctl list devices available -j`, keeping eligible iOS 16+ simulators
/// while excluding pool-owned UDIDs and all `exact3-*` harness/pool devices.
pub fn parse_available_simulators(
    inventory_json: &str,
    pool_udids: &BTreeSet<String>,
) -> Result<Vec<HumanSimulator>> {
    let inv: SimctlInventory<'_> = serde_json::from_str(inventory_json)
        .map_err(|e| format!("simctl device inventory is not JSON: {e}"))?;
    let_or_return!(Some(devices) = inv.devices =>
        Err("simctl device inventory has no devices object".into()));
    let mut out = Vec::new();
    for (runtime, rows) in devices {
        if parse_ios_version(&runtime).is_none_or(|(major, _, _)| major < MIN_IOS_MAJOR) {
            continue;
        }
        for row in rows {
            if row.is_available == Some(false) {
                continue;
            }
            let (Some(Text(udid)), Some(Text(name))) = (row.udid, row.name) else {
                continue;
            };
            if pool_udids.contains(udid.as_ref()) || name.starts_with("exact3-") {
                continue;
            }
            out.push(HumanSimulator {
                udid: udid.into_owned(),
                name: name.into_owned(),
                runtime: runtime.as_ref().to_owned(),
                state: row
                    .state
                    .map_or_else(|| "Shutdown".into(), |t| t.0.into_owned()),
                device_type: row
                    .device_type
                    .map_or_else(String::new, |t| t.0.into_owned()),
            });
        }
    }
    out.sort_by(|a, b| cmp_human(a, b, None));
    Ok(out)
}

/// Pure simulator selection following LLP 1199 D2 precedence.
pub fn select_simulator(
    candidates: &[HumanSimulator],
    query: Option<&str>,
    installed_udids: &BTreeSet<String>,
    remembered: Option<&str>,
) -> Selection {
    if candidates.is_empty() {
        return Selection::NotFound(
            "no available iOS 16+ simulator was found; install an iOS simulator runtime in Xcode"
                .into(),
        );
    }
    let chosen = |device: &HumanSimulator, matched_by_substring| Selection::Chosen {
        device: device.clone(),
        matched_by_substring,
    };
    if let Some(raw) = query.map(str::trim).filter(|q| !q.is_empty()) {
        if let Some(exact) = candidates.iter().find(|d| d.udid == raw) {
            return chosen(exact, false);
        }
        if let Some(best) = candidates
            .iter()
            .filter(|d| d.name == raw)
            .min_by(|a, b| cmp_human(a, b, remembered))
        {
            return chosen(best, false);
        }
        let needle = raw.as_bytes();
        let matches = |s: &[u8]| s.eq_ignore_ascii_case(needle);
        let mut sub: Vec<_> = candidates
            .iter()
            .filter(|d| {
                d.udid.as_bytes().get(..needle.len()).is_some_and(matches)
                    || d.name.as_bytes().windows(needle.len()).any(matches)
            })
            .collect();
        if sub.is_empty() {
            return Selection::NotFound(format!(
                "no available iOS 16+ simulator matches `{raw}`. These are available:"
            ));
        }
        sub.sort_by(|a, b| cmp_human(a, b, remembered));
        let first_name = sub[0].name.as_str();
        return_if!(sub[1..].iter().any(|d| d.name != first_name) =>
            Selection::Ambiguous(sub.into_iter().cloned().collect()));
        return chosen(sub[0], true);
    }

    let any_iphone = candidates.iter().any(HumanSimulator::is_iphone);
    let pool = candidates.iter().filter(|d| !any_iphone || d.is_iphone());
    let booted: Vec<_> = pool.clone().filter(|d| d.is_booted()).collect();
    return_if!(booted.len() == 1 => chosen(booted[0], false));
    if booted.len() > 1 {
        let mut with_app = booted
            .iter()
            .copied()
            .filter(|d| installed_udids.contains(&d.udid));
        let first_app = with_app.next();
        if let (Some(only), None) = (first_app, with_app.next()) {
            return chosen(only, false);
        }
        if let Some(last) = remembered {
            if let Some(found) = booted.iter().copied().find(|d| {
                d.udid == last && (first_app.is_none() || installed_udids.contains(&d.udid))
            }) {
                return chosen(found, false);
            }
        }
        let mut sorted: Vec<_> = booted.into_iter().cloned().collect();
        sorted.sort_by(|a, b| cmp_human(a, b, remembered));
        return Selection::Ambiguous(sorted);
    }

    let pro = |d: &HumanSimulator| d.device_type.ends_with("-Pro") || d.name.ends_with(" Pro");
    let best = pool.min_by(|a, b| {
        let preferred = |d: &HumanSimulator| (remembered == Some(&d.udid), pro(d));
        preferred(b)
            .cmp(&preferred(a))
            .then_with(|| cmp_human(a, b, None))
    });
    chosen(best.expect("the pool has at least one candidate"), false)
}

/// Read the app's remembered human simulator UDID from `<app>/.exact/simulator`.
pub fn read_remembered(app: &Path) -> Option<String> {
    fs::read_to_string(app.join(".exact/simulator"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Atomically persist the app's chosen human simulator UDID into `<app>/.exact/simulator`.
pub fn write_remembered(app: &Path, udid: &str) -> Result<()> {
    let dir = app.join(".exact");
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".simulator.tmp.{}", std::process::id()));
    let dst = dir.join("simulator");
    fs::write(&tmp, format!("{udid}\n")).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &dst).map_err(|e| format!("rename {}: {e}", dst.display()))?;
    Ok(())
}

/// Parse `<bundle-id>: <pid>` from `xcrun simctl launch` stdout.
pub fn parse_launch_pid(stdout: &str) -> Option<u32> {
    stdout.lines().rev().find_map(|line| {
        let (_, right) = line.rsplit_once(':')?;
        let pid: u32 = right.trim().parse().ok()?;
        (pid > 0).then_some(pid)
    })
}

/// Build a PID-scoped simulator log-stream predicate (never filtering on the shared `Hello` binary).
pub fn log_predicate(pid: Option<u32>) -> String {
    match pid {
        Some(pid) => format!("processID == {pid} OR eventMessage BEGINSWITH \"Exact refused\""),
        None => "eventMessage BEGINSWITH \"Exact refused\"".to_string(),
    }
}

/// Read pool-owned simulator UDIDs from the user cache directory (`.cache/exact3/simulator-pool-v1`) if present.
pub fn read_pool_udids() -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let_or_return!(Some(home) = std::env::var_os("HOME") => ids);
    let root = Path::new(&home).join(".cache/exact3/simulator-pool-v1");
    let_or_return!(Ok(entries) = fs::read_dir(root) => ids);
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let rows = match &value {
            Value::Array(rows) => rows.as_slice(),
            row => std::slice::from_ref(row),
        };
        for id in rows.iter().filter_map(|row| row["id"].as_str()) {
            if !id.is_empty() {
                ids.insert(id.to_owned());
            }
        }
    }
    ids
}

/// Enumerate eligible human iOS 16+ simulators on this Mac.
pub fn list_available() -> Result<Vec<HumanSimulator>> {
    reject_if!(!cfg!(target_os = "macos") =>
        Failure::environment("iOS Simulator launches require macOS with Xcode installed"));
    let json = simulator::simctl(&["list", "devices", "available", "-j"])?;
    parse_available_simulators(&json, &read_pool_udids())
}

/// Check which booted candidates currently have `bundle_id` installed.
pub fn installed_on(booted: &[HumanSimulator], bundle_id: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    return_if!(!cfg!(target_os = "macos") => out);
    for sim in booted {
        if simulator::simctl(&["get_app_container", &sim.udid, bundle_id]).is_ok() {
            out.insert(sim.udid.clone());
        }
    }
    out
}

/// Boot `sim` if shut down and bring Simulator (or Device Hub) forward unless `EXACT_SHOW_SIMULATOR=0`.
pub fn boot_and_raise(sim: &HumanSimulator) -> Result<()> {
    if !sim.is_booted() {
        if let Err(err) = simulator::simctl(&["boot", &sim.udid]) {
            reject_if!(!err.to_string().contains("current state: Booted") => err);
        }
    }
    // A device counts as booted while its first start still moves data.
    let boot = || simulator::simctl(&["bootstatus", &sim.udid, "-b"]);
    let stage = "starting the Simulator, which takes minutes the first time";
    crate::stage(stage, boot)?;
    if std::env::var_os("EXACT_SHOW_SIMULATOR").as_deref() != Some(std::ffi::OsStr::new("0")) {
        let opened = Command::new("open")
            .args(["-a", "Simulator", "--args", "-CurrentDeviceUDID", &sim.udid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !opened {
            let _ = Command::new("open")
                .arg(format!("devices://device/open?id={}", sim.udid))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    Ok(())
}

/// Install `publication` onto `sim` and launch it in interactive live-clock mode, returning the PID.
pub fn launch_interactive(
    sim: &HumanSimulator,
    publication: &Publication,
    url: &str,
) -> Result<Option<u32>> {
    launch_bundle(sim, &publication.bundle, &publication.identifier, url)
}

/// Install `bundle` onto `sim` and launch it, returning the PID. With a URL it opens there in
/// interactive live-clock mode. Without one it starts with no arguments, as from the Home Screen.
pub fn launch_bundle<'a>(
    sim: &HumanSimulator,
    bundle: &Path,
    identifier: &str,
    url: impl Into<Option<&'a str>>,
) -> Result<Option<u32>> {
    match url.into() {
        Some(url) => launch_with_edits(sim, bundle, identifier, url, None),
        None => install_and_launch(sim, bundle, identifier, &[]),
    }
}

/// The installed `.app` bundle path inside `sim` for `identifier`.
pub fn app_container(sim: &HumanSimulator, identifier: &str) -> Result<std::path::PathBuf> {
    let path = simulator::simctl(&["get_app_container", &sim.udid, identifier, "app"])?;
    Ok(std::path::PathBuf::from(path.trim()))
}

pub fn launch_with_edits(
    sim: &HumanSimulator,
    bundle: &Path,
    identifier: &str,
    url: &str,
    edits: Option<&Path>,
) -> Result<Option<u32>> {
    install_and_launch(sim, bundle, identifier, &interactive(url, edits)?)
}

/// Only this launch receives the fixture directory. Its socket accepts display changes.
pub fn launch_preview(
    sim: &HumanSimulator,
    bundle: &Path,
    identifier: &str,
    folder: &Path,
    edits: Option<&Path>,
) -> Result<Option<u32>> {
    let mut arguments = interactive("exact3:///", edits)?;
    arguments.extend([
        "--preview-data",
        folder.to_str().ok_or("invalid preview folder path")?,
    ]);
    install_and_launch(sim, bundle, identifier, &arguments)
}

/// Starts the installed app again.
pub fn relaunch_with_edits(
    sim: &HumanSimulator,
    identifier: &str,
    url: &str,
    edits: Option<&Path>,
) -> Result<Option<u32>> {
    launch(sim, identifier, &interactive(url, edits)?)
}

fn interactive<'a>(url: &'a str, edits: Option<&'a Path>) -> Result<Vec<&'a str>> {
    let mut arguments = vec!["--interactive", "--url", url];
    if let Some(path) = edits {
        arguments.extend([
            if path.ends_with("live.json") {
                "--live-revision"
            } else {
                "--edit-socket"
            },
            path.to_str().ok_or("invalid edit socket path")?,
        ]);
    }
    Ok(arguments)
}

fn install_and_launch(
    sim: &HumanSimulator,
    bundle: &Path,
    identifier: &str,
    arguments: &[&str],
) -> Result<Option<u32>> {
    let bundle = bundle.to_str().ok_or("stamped bundle path is not UTF-8")?;
    crate::stage("installing and opening the app", || {
        simulator::simctl(&["install", &sim.udid, bundle])?;
        launch(sim, identifier, arguments)
    })
}

fn launch(sim: &HumanSimulator, identifier: &str, arguments: &[&str]) -> Result<Option<u32>> {
    let launch = [
        "launch",
        "--terminate-running-process",
        &sim.udid,
        identifier,
    ];
    let stdout = simulator::simctl(&[&launch, arguments].concat())?;
    Ok(parse_launch_pid(&stdout))
}

/// Where a development launch opens the app in `bundle`: its `start_url`, or the root. The launch
/// names it because an explicit location keeps a saved one from the run before out.
pub fn first_url(app: &Path, bundle: &Path) -> Result<String> {
    Ok(launch_details(app, bundle)?.0)
}

/// The initial URL and whether one resident listener can update the whole app.
pub fn launch_details(app: &Path, bundle: &Path) -> Result<(String, bool)> {
    let bytes = fs::read(bundle.join("hello.plan"))?;
    let plan = exact_plan::Plan::decode(&bytes).map_err(|e| e.to_string())?;
    let entry = crate::admit::fresh_entry(&plan, &contract::Manifest::read(app)?.json)?;
    let edits = crate::build::resident::Resident::accepts_edits(&plan, bundle);
    Ok((entry.unwrap_or_else(|| "exact3:///".into()), edits))
}

/// Spawn a PID-scoped simulator log stream forwarding lines to stderr.
pub fn spawn_log_stream(udid: &str, pid: Option<u32>) -> Result<Child> {
    let predicate = log_predicate(pid);
    simulator::log_stream(udid, "compact")
        .args(["--predicate", &predicate])
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| Failure::environment(format!("cannot start simulator log stream: {e}")))
}

#[cfg(test)]
#[path = "interactive_tests.rs"]
mod interactive_tests;
