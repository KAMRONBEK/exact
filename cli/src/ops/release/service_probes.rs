//! Machine-readiness probes and dev background-schedule cleanup for Step 5d services (LLP 1279).

use std::{path::Path, process::Command};

#[cfg(target_os = "linux")]
pub(crate) fn linux_service_gaps() -> Vec<String> {
    let mut gaps = Vec::new();
    if !has_shared_lib(c"libsecret-1.so.0") {
        gaps.push("secrets: libsecret-1.so.0 is missing (install libsecret-1-0) for org.freedesktop.secrets".into());
    } else if !dbus_session_has("org.freedesktop.secrets") {
        gaps.push("secrets: org.freedesktop.secrets is not running on the D-Bus session bus (start gnome-keyring or KWallet; Exact never writes secrets to plain files)".into());
    }
    if let Some(g) = linux_tpm_gap() {
        gaps.push(g);
    }
    if !dbus_session_has("org.freedesktop.portal.Desktop") {
        gaps.push("files: xdg-desktop-portal (org.freedesktop.portal.Desktop) is not running on the D-Bus session bus".into());
    }
    if !Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        gaps.push("background: systemd --user is not running (closed-app Linux background timers require a systemd user manager)".into());
    }
    gaps
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn linux_service_gaps() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn has_shared_lib(name: &'static std::ffi::CStr) -> bool {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }
    let h = unsafe { dlopen(name.as_ptr(), 1) };
    if h.is_null() {
        false
    } else {
        unsafe {
            dlclose(h);
        }
        true
    }
}

#[cfg(target_os = "linux")]
fn dbus_session_has(bus_name: &str) -> bool {
    let (dq, sq) = (format!("\"{bus_name}\""), format!("'{bus_name}'"));
    for method in [
        "org.freedesktop.DBus.ListNames",
        "org.freedesktop.DBus.ListActivatableNames",
    ] {
        for (bin, args, needle) in [
            (
                "dbus-send",
                &[
                    "--session",
                    "--print-reply",
                    "--dest=org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    method,
                ][..],
                &dq,
            ),
            (
                "gdbus",
                &[
                    "call",
                    "--session",
                    "-d",
                    "org.freedesktop.DBus",
                    "-o",
                    "/org/freedesktop/DBus",
                    "-m",
                    method,
                ][..],
                &sq,
            ),
        ] {
            if Command::new(bin)
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains(needle.as_str()))
            {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn linux_tpm_gap() -> Option<String> {
    let (mut found, mut perm) = (false, None);
    for dev in ["/dev/tpmrm0", "/dev/tpm0"] {
        if !Path::new(dev).exists() {
            continue;
        }
        found = true;
        match std::fs::OpenOptions::new().read(true).write(true).open(dev) {
            Ok(_) => {
                perm = None;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                perm.get_or_insert(dev);
            }
            Err(_) => {}
        }
    }
    if !found
        && std::env::var("TSS2_TCTI")
            .ok()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Some(
            "hardware keys: no TPM 2.0 device (/dev/tpmrm0 or /dev/tpm0) is present".into(),
        );
    }
    if let Some(dev) = perm {
        return Some(format!(
            "hardware keys: TPM 2.0 device {dev} cannot be opened (add user to `tss` group)"
        ));
    }
    (!has_shared_lib(c"libtss2-tctildr.so.0")).then(|| {
        "hardware keys: libtss2-tctildr.so.0 is not installed (install libtss2-tctildr0)".into()
    })
}

#[cfg(windows)]
pub(crate) fn windows_service_gaps() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let mut gaps = Vec::new();
    #[link(name = "ncrypt")]
    unsafe extern "system" {
        fn NCryptOpenStorageProvider(prov: *mut usize, name: *const u16, flags: u32) -> i32;
        fn NCryptFreeObject(obj: usize) -> i32;
    }
    let name: Vec<u16> = "Microsoft Platform Crypto Provider\0"
        .encode_utf16()
        .collect();
    let mut prov = 0usize;
    let rc = unsafe { NCryptOpenStorageProvider(&mut prov, name.as_ptr(), 0) };
    if rc != 0 || prov == 0 {
        gaps.push(format!("hardware keys: Windows Platform Crypto Provider (TPM 2.0) unavailable (status=0x{:08x})", rc as u32));
    } else {
        unsafe { NCryptFreeObject(prov) };
    }
    if !Command::new("schtasks.exe")
        .args(["/Query", "/TN", "\\"])
        .creation_flags(0x0800_0000)
        .output()
        .is_ok_and(|o| o.status.success())
    {
        gaps.push("background: Windows Task Scheduler (schtasks.exe) is not reachable".into());
    }
    gaps
}
#[cfg(not(windows))]
pub(crate) fn windows_service_gaps() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "macos")]
pub(crate) fn watchos_service_gaps() -> Vec<String> {
    let mut gaps = Vec::new();
    if !Command::new("xcrun")
        .args(["--sdk", "watchsimulator", "--show-sdk-path"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        gaps.push("watchos: watchOS Simulator SDK is not installed in Xcode".into());
    }
    let target_ok = Command::new("rustc")
        .args([
            "--print",
            "target-libdir",
            "--target",
            "aarch64-apple-watchos-sim",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| Path::new(String::from_utf8_lossy(&o.stdout).trim()).is_dir());
    if !target_ok {
        gaps.push("watchos: Rust target `aarch64-apple-watchos-sim` is missing (run `rustup target add aarch64-apple-watchos-sim`)".into());
    }
    gaps
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn watchos_service_gaps() -> Vec<String> {
    Vec::new()
}

pub(crate) fn app_machine_service_warnings(
    app_dir: &Path,
    manifest: &serde_json::Value,
    host: Option<&str>,
) -> Vec<String> {
    let need = exact_library_build::services_need(
        app_dir,
        manifest,
        exact_library_build::Host::for_target(host),
    );
    if !need.any() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let keep = |g: &String| {
        ((g.starts_with("secrets:") || g.starts_with("hardware keys:")) && need.secrets)
            || (g.starts_with("files:") && need.files)
            || (g.starts_with("background:") && need.background)
    };
    if cfg!(target_os = "linux") && matches!(host, None | Some("linux")) {
        out.extend(linux_service_gaps().into_iter().filter(keep));
    }
    if cfg!(windows) && matches!(host, None | Some("windows")) {
        out.extend(windows_service_gaps().into_iter().filter(keep));
    }
    if cfg!(target_os = "macos") && (host == Some("watchos") || manifest.get("watch").is_some()) {
        out.extend(watchos_service_gaps());
    }
    out
}

pub(crate) fn clean_dev_background_schedules(
    app_dir: &Path,
) -> Result<Option<(String, usize)>, String> {
    let Ok(manifest) = contract::Manifest::read(app_dir) else {
        return Ok(None);
    };
    let Some(app_id) = manifest
        .json
        .pointer("/app/id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };
    Ok(Some((
        app_id.to_owned(),
        exact_linux_api::bg_names::clean_app_schedules(app_id, true)?,
    )))
}

#[cfg(test)]
mod tests {
    use super::clean_dev_background_schedules;
    #[test]
    fn clean_dev_background_schedules_ignores_missing_manifest() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(clean_dev_background_schedules(dir.path()).unwrap(), None);
    }
}
