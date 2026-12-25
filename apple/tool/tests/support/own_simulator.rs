//! A simulator that one test creates, uses and deletes. It never takes a device that exists
//! already, booted or not, because another session may be using it.
#![allow(dead_code)] // Each test program calls a part of this file.
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

pub struct SimulatorLease {
    pub udid: String,
    xcrun: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

/// The tests of one program take turns, so that they boot one device at a time.
static TURN: Mutex<()> = Mutex::new(());

impl Drop for SimulatorLease {
    fn drop(&mut self) {
        for command in ["shutdown", "delete"] {
            let _ = Command::new(&self.xcrun)
                .args(["simctl", command, &self.udid])
                .output();
        }
    }
}

/// Boots a new device of the newest iOS runtime. `None` means that no iOS runtime is installed.
pub fn acquire_simulator() -> Option<SimulatorLease> {
    create(Path::new("xcrun"), "iPhone 17 Pro")
}

/// Like `acquire_simulator`, with the folding model where a runtime supports it.
pub fn acquire_duo_or_ios_simulator() -> Option<SimulatorLease> {
    create(Path::new("xcrun"), "iPhone Duo")
}

pub fn create(xcrun: &Path, model: &str) -> Option<SimulatorLease> {
    let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let simctl = |args: &[&str]| {
        let out = Command::new(xcrun).arg("simctl").args(args).output();
        let out = out.expect("run simctl");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "simctl {args:?}: {error}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let list: serde_json::Value =
        serde_json::from_str(&simctl(&["list", "runtimes", "-j"])).unwrap();
    let id = |row: &serde_json::Value| row["identifier"].as_str().unwrap().to_owned();
    let supports = |row: &serde_json::Value| {
        let mut models = row["supportedDeviceTypes"].as_array().unwrap().iter();
        models.any(|row| row["name"] == model)
    };
    // The folding model has runtimes of its own. One can share its version with the general
    // runtime, and then has the longer identifier.
    let runtime = list["runtimes"]
        .as_array()?
        .iter()
        .filter(|row| row["isAvailable"] == true && id(row).contains(".SimRuntime.iOS-"))
        .max_by_key(|row| {
            let version = row["version"].as_str().unwrap().split('.');
            let version: Vec<u32> = version.map(|part| part.parse().unwrap()).collect();
            (supports(row), version, Reverse(id(row).len()))
        })?;
    let models = runtime["supportedDeviceTypes"].as_array().unwrap();
    let phone = |row: &&serde_json::Value| row["name"].as_str().unwrap().starts_with("iPhone");
    let device = models
        .iter()
        .find(|row| row["name"] == model)
        .or_else(|| models.iter().find(phone))
        .expect("the iOS runtime supports an iPhone");
    let name = format!("exact3-own-{}", std::process::id());
    let udid = simctl(&["create", &name, &id(device), &id(runtime)]);
    eprintln!("created {} on {} ({udid})", device["name"], runtime["name"]);
    let lease = SimulatorLease {
        udid,
        xcrun: xcrun.into(),
        _guard: guard,
    };
    simctl(&["bootstatus", &lease.udid, "-b"]);
    Some(lease)
}
