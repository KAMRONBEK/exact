//! Borrows a simulator for the fold tests, a Duo when there is one.
use std::process::Command;

pub struct SimulatorLease {
    pub udid: String,
    pub name: String,
    pub runtime: String,
    booted_by_us: bool,
    _guard: std::sync::MutexGuard<'static, ()>,
}

static SIM_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Drop for SimulatorLease {
    fn drop(&mut self) {
        if self.booted_by_us {
            let _ = Command::new("xcrun")
                .args(["simctl", "shutdown", &self.udid])
                .output();
        }
    }
}

pub fn acquire_duo_or_ios_simulator() -> Option<SimulatorLease> {
    let guard = SIM_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let out = Command::new("xcrun")
        .args(["simctl", "list", "devices", "available", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let devices = json.get("devices")?.as_object()?;
    let mut runtimes: Vec<(&String, &serde_json::Value)> = devices
        .iter()
        .filter(|(rt, _)| rt.contains("iOS"))
        .collect();
    // Prefer newest iOS runtime first.
    runtimes.sort_by(|a, b| b.0.cmp(a.0));

    let mut booted_duo: Option<(String, String, String)> = None;
    let mut shutdown_duo: Option<(String, String, String)> = None;
    let mut booted_any: Option<(String, String, String)> = None;
    let mut fallback_iphone: Option<(String, String, String)> = None;

    for (rt, list) in runtimes {
        let Some(arr) = list.as_array() else {
            continue;
        };
        for dev in arr {
            if !dev
                .get("isAvailable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(udid) = dev.get("udid").and_then(|v| v.as_str()) else {
                continue;
            };
            let state = dev.get("state").and_then(|v| v.as_str()).unwrap_or("");
            let name = dev.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let is_duo = name.contains("Duo");
            if state == "Booted" {
                if is_duo && booted_duo.is_none() {
                    booted_duo = Some((udid.to_owned(), name.to_owned(), rt.clone()));
                } else if booted_any.is_none() {
                    booted_any = Some((udid.to_owned(), name.to_owned(), rt.clone()));
                }
            } else if is_duo && shutdown_duo.is_none() {
                shutdown_duo = Some((udid.to_owned(), name.to_owned(), rt.clone()));
            } else if fallback_iphone.is_none() && name.contains("iPhone") {
                fallback_iphone = Some((udid.to_owned(), name.to_owned(), rt.clone()));
            }
        }
    }

    if let Some((udid, name, runtime)) = booted_duo {
        return Some(SimulatorLease {
            udid,
            name,
            runtime,
            booted_by_us: false,
            _guard: guard,
        });
    }
    if let Some((udid, name, runtime)) = shutdown_duo {
        let boot = Command::new("xcrun")
            .args(["simctl", "boot", &udid])
            .output()
            .ok();
        let ok = boot.as_ref().is_some_and(|b| {
            b.status.success()
                || String::from_utf8_lossy(&b.stderr)
                    .contains("Unable to boot device in current state: Booted")
        });
        if ok {
            let ready = Command::new("xcrun")
                .args(["simctl", "bootstatus", &udid, "-b"])
                .output()
                .ok();
            if ready.as_ref().is_some_and(|r| r.status.success()) {
                return Some(SimulatorLease {
                    udid,
                    name,
                    runtime,
                    booted_by_us: true,
                    _guard: guard,
                });
            }
            let _ = Command::new("xcrun")
                .args(["simctl", "shutdown", &udid])
                .output();
        }
    }
    if let Some((udid, name, runtime)) = booted_any {
        return Some(SimulatorLease {
            udid,
            name,
            runtime,
            booted_by_us: false,
            _guard: guard,
        });
    }
    let (udid, name, runtime) = fallback_iphone?;
    let boot = Command::new("xcrun")
        .args(["simctl", "boot", &udid])
        .output()
        .ok()?;
    if !boot.status.success()
        && !String::from_utf8_lossy(&boot.stderr)
            .contains("Unable to boot device in current state: Booted")
    {
        return None;
    }
    let ready = Command::new("xcrun")
        .args(["simctl", "bootstatus", &udid, "-b"])
        .output()
        .ok()?;
    if !ready.status.success() {
        let _ = Command::new("xcrun")
            .args(["simctl", "shutdown", &udid])
            .output();
        return None;
    }
    Some(SimulatorLease {
        udid,
        name,
        runtime,
        booted_by_us: true,
        _guard: guard,
    })
}
