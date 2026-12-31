//! Canonical one-to-one naming and cleanup for desktop background schedules (Linux `systemd` user
//! units and Windows Task Scheduler tasks, LLP 1279 step 5d).

use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Encodes `raw` into a strictly one-to-one, lowercase ASCII component (`-` never appears, so `-`
/// is an unambiguous delimiter; empty encodes as `_z`; values over 80 bytes hash with `_h`).
pub fn encode_component(raw: &str) -> String {
    if raw.is_empty() {
        return "_z".to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.') {
            out.push(b as char);
        } else {
            out.push('_');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    if out.len() <= 80 {
        return out;
    }
    let digest = Sha256::digest(raw.as_bytes());
    let prefix: String = raw
        .bytes()
        .filter(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.'))
        .take(40)
        .map(|b| b as char)
        .collect();
    let mut hashed = format!("{prefix}_h");
    for &b in &digest[..16] {
        hashed.push(HEX[(b >> 4) as usize] as char);
        hashed.push(HEX[(b & 0x0f) as usize] as char);
    }
    hashed
}

fn mode_tag(dev: bool) -> &'static str {
    if dev {
        "dev"
    } else {
        "app"
    }
}

pub fn systemd_unit_prefix(app_id: &str, dev: bool) -> String {
    format!("exact-{}-{}-", mode_tag(dev), encode_component(app_id))
}

pub fn systemd_unit_base(app_id: &str, dev: bool, task_id: &str, one_shot: bool) -> String {
    format!(
        "{}{}-{}",
        systemd_unit_prefix(app_id, dev),
        encode_component(task_id),
        if one_shot { "o" } else { "r" }
    )
}

pub fn windows_task_folder(app_id: &str, dev: bool) -> String {
    format!("\\Exact\\{}\\{}", mode_tag(dev), encode_component(app_id))
}

pub fn windows_task_name(app_id: &str, dev: bool, task_id: &str, one_shot: bool) -> String {
    format!(
        "{}\\{}-{}",
        windows_task_folder(app_id, dev),
        encode_component(task_id),
        if one_shot { "o" } else { "r" }
    )
}

pub fn systemd_user_dir() -> Result<(PathBuf, bool), String> {
    if let Ok(dir) = std::env::var("EXACT_SYSTEMD_USER_DIR") {
        if !dir.is_empty() {
            return Ok((PathBuf::from(dir), true));
        }
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".config"))
        })
        .ok_or_else(|| "set HOME or XDG_CONFIG_HOME to an absolute path".to_owned())?;
    Ok((config.join("systemd").join("user"), false))
}

#[cfg(target_os = "linux")]
pub fn systemd_user_running() -> bool {
    std::process::Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .is_ok_and(|out| out.status.success())
}

pub fn clean_systemd_units_in_dir(
    dir: &Path,
    app_id: &str,
    dev: bool,
    live_systemd: bool,
) -> Result<usize, String> {
    if !dir.is_dir() {
        return Ok(0);
    }
    let prefix = systemd_unit_prefix(app_id, dev);
    let (mut removed, mut timers, mut files) = (0usize, Vec::new(), Vec::new());
    for entry in fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let Some(s) = name.to_str().filter(|s| s.starts_with(&prefix)) else {
            continue;
        };
        if s.ends_with(".timer") {
            timers.push(s.to_owned());
            files.push(entry.path());
        } else if s.ends_with(".service") {
            files.push(entry.path());
        }
    }
    #[cfg(target_os = "linux")]
    if live_systemd {
        for timer in &timers {
            let _ = std::process::Command::new("systemctl")
                .args(["--user", "disable", "--now", timer])
                .output();
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (&timers, live_systemd);
    for path in &files {
        if fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    #[cfg(target_os = "linux")]
    if live_systemd && removed > 0 {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .output();
    }
    Ok(removed)
}

#[cfg(windows)]
pub fn list_windows_scheduled_tasks(app_id: &str, dev: bool) -> Result<Vec<String>, String> {
    use std::os::windows::process::CommandExt;
    let prefix = format!("{}\\", windows_task_folder(app_id, dev));
    let Ok(out) = std::process::Command::new("schtasks.exe")
        .args(["/Query", "/FO", "CSV", "/NH"])
        .creation_flags(0x0800_0000)
        .output()
    else {
        return Ok(Vec::new());
    };
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(tn) = line
            .trim()
            .strip_prefix('"')
            .and_then(|r| r.split('"').next())
        {
            if tn.starts_with(&prefix) && !names.iter().any(|n| n == tn) {
                names.push(tn.to_owned());
            }
        }
    }
    Ok(names)
}

pub fn clean_app_schedules(app_id: &str, dev: bool) -> Result<usize, String> {
    #[cfg(target_os = "linux")]
    {
        let (dir, test_override) = systemd_user_dir()?;
        clean_systemd_units_in_dir(&dir, app_id, dev, !test_override && systemd_user_running())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let tasks = list_windows_scheduled_tasks(app_id, dev)?;
        Ok(tasks
            .iter()
            .filter(|tn| {
                std::process::Command::new("schtasks.exe")
                    .args(["/Delete", "/TN", tn.as_str(), "/F"])
                    .creation_flags(0x0800_0000)
                    .output()
                    .is_ok_and(|o| o.status.success())
            })
            .count())
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app_id, dev);
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_prefixes_dev_and_cleanup_never_collide() {
        assert_ne!(encode_component("a/b"), encode_component("a_b"));
        assert_ne!(encode_component("com.foo"), encode_component("com.foo-bar"));
        assert_ne!(
            encode_component("App").to_ascii_lowercase(),
            encode_component("app").to_ascii_lowercase()
        );
        assert_ne!(encode_component(""), encode_component("_z"));
        assert!(!encode_component("com.foo-bar").contains('-'));
        let (la, lb) = (
            format!("{}/a", "x".repeat(90)),
            format!("{}_a", "x".repeat(90)),
        );
        assert_ne!(encode_component(&la), encode_component(&lb));
        assert!(encode_component(&la).len() <= 80);

        assert!(!format!(
            "{}.timer",
            systemd_unit_base("com.foo-bar", false, "sync", false)
        )
        .starts_with(&systemd_unit_prefix("com.foo", false)));
        assert_ne!(
            systemd_unit_base("com.foo", false, "sync-o", false),
            systemd_unit_base("com.foo", false, "sync", true)
        );
        assert_ne!(
            windows_task_folder("com.foo", false),
            windows_task_folder("com.foo", true)
        );
        assert_ne!(
            windows_task_name("com.foo", false, "a/b", false),
            windows_task_name("com.foo", false, "a_b", false)
        );

        let dir = tempfile::tempdir().unwrap();
        let foo_p_t = dir.path().join(format!(
            "{}.timer",
            systemd_unit_base("com.foo", false, "sync", false)
        ));
        let foo_p_s = dir.path().join(format!(
            "{}.service",
            systemd_unit_base("com.foo", false, "sync", false)
        ));
        let foo_d_t = dir.path().join(format!(
            "{}.timer",
            systemd_unit_base("com.foo", true, "sync", false)
        ));
        let other = dir.path().join(format!(
            "{}.timer",
            systemd_unit_base("com.foo-bar", false, "sync", false)
        ));
        for p in [&foo_p_t, &foo_p_s, &foo_d_t, &other] {
            fs::write(p, "[Unit]\n").unwrap();
        }
        assert_eq!(
            clean_systemd_units_in_dir(dir.path(), "com.foo", true, false).unwrap(),
            1
        );
        assert!(!foo_d_t.exists() && foo_p_t.exists() && foo_p_s.exists() && other.exists());
        assert_eq!(
            clean_systemd_units_in_dir(dir.path(), "com.foo", false, false).unwrap(),
            2
        );
        assert!(!foo_p_t.exists() && !foo_p_s.exists() && other.exists());
    }
}
