//! Linux `systemd` user timer backend for compiled app-code background work (LLP 1279 step 5d).
//!
//! Creates per-app, dev-isolated user units via [`exact_linux_api::bg_names`] under
//! `$XDG_CONFIG_HOME/systemd/user/` invoking `<exe> --background <source>` without opening any window.

use super::{check_no_control_chars, BgTaskSpec, DesktopBgBackend, DesktopBgOps};
use exact_library_session::ServiceError;
pub use exact_linux_api::bg_names::{
    clean_app_schedules, systemd_unit_base, systemd_unit_prefix, systemd_user_dir,
    systemd_user_running,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exit code returned by `--background <source> --require-network` when no non-loopback route is
/// up, telling `systemd` (`RestartForceExitStatus=75`) to retry after `RestartSec`.
pub const EX_TEMPFAIL: i32 = 75;

pub fn clean_app_systemd_units(app_id: &str, dev: bool) -> Result<usize, String> {
    clean_app_schedules(app_id, dev)
}

fn systemctl_program() -> String {
    std::env::var("EXACT_SYSTEMCTL_BIN")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "systemctl".to_owned())
}

fn run_systemctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new(systemctl_program())
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("systemctl --user {}: {e}", args.join(" ")))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let detail = if stderr.is_empty() {
        format!("exit {}", out.status)
    } else {
        stderr
    };
    Err(format!(
        "systemctl --user {} failed: {detail}",
        args.join(" ")
    ))
}

fn systemctl_user_running() -> bool {
    Command::new(systemctl_program())
        .args(["--user", "show-environment"])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn escape_systemd(raw: &str, quote_exec: bool, escape_dollar: bool, drop_ctrl: bool) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    if quote_exec {
        out.push('"');
    }
    for ch in raw.chars() {
        match ch {
            '\\' | '"' if quote_exec => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            '$' if escape_dollar => out.push_str("$$"),
            c if c.is_control() => {
                if !drop_ctrl {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    if quote_exec {
        out.push('"');
    }
    out
}

/// Renders the `.service` and `.timer` unit text for one Linux background task (B.4).
pub fn render_systemd_units(
    app_id: &str,
    exe: &Path,
    task_id: &str,
    source: &str,
    earliest_ms: Option<u64>,
    one_shot: bool,
    req_net: bool,
    req_power: bool,
) -> Result<(String, String), ServiceError> {
    check_no_control_chars("background source", source)?;
    let exe_str = exe.to_string_lossy();
    check_no_control_chars("executable path", &exe_str)?;

    let delay_secs = earliest_ms.unwrap_or(60_000).max(1_000) / 1_000;
    let desc_task = escape_systemd(task_id, false, false, false);
    let desc_app = escape_systemd(app_id, false, false, false);
    let cond_exe = escape_systemd(&exe_str, false, false, true);
    let cond_power = if req_power {
        "ConditionACPower=true\n"
    } else {
        ""
    };
    let mut exec = format!(
        "{} --background {}",
        escape_systemd(&exe_str, true, true, false),
        escape_systemd(source, true, true, false)
    );
    if req_net {
        exec.push_str(" --require-network");
    }
    let env_line = escape_systemd(
        &format!("EXACT_BACKGROUND_TASK={task_id}"),
        true,
        false,
        false,
    );
    let service_restart = if req_net {
        format!("Type=exec\nRestartForceExitStatus={EX_TEMPFAIL}\nRestartSec=60s\n")
    } else {
        "Type=oneshot\n".to_owned()
    };
    let service_text = format!(
        "[Unit]\n\
         Description=Exact background task {desc_task} for {desc_app}\n\
         ConditionFileIsExecutable={cond_exe}\n\
         {cond_power}\n\
         [Service]\n\
         {service_restart}\
         ExecStart={exec}\n\
         Environment={env_line}\n"
    );
    let repeat_line = if one_shot {
        String::new()
    } else {
        format!("OnUnitActiveSec={delay_secs}s\n")
    };
    let timer_text = format!(
        "[Unit]\n\
         Description=Exact background timer {desc_task} for {desc_app}\n\
         ConditionFileIsExecutable={cond_exe}\n\n\
         [Timer]\n\
         OnActiveSec={delay_secs}s\n\
         {repeat_line}\
         AccuracySec=1s\n\n\
         [Install]\n\
         WantedBy=timers.target\n"
    );
    Ok((service_text, timer_text))
}

/// Checks whether Linux currently has at least one non-loopback UP IPv4 or IPv6 route.
pub fn linux_has_network_route() -> bool {
    if let Ok(v) = std::env::var("EXACT_LINUX_NET_ONLINE") {
        match v.trim() {
            "0" | "false" => return false,
            "1" | "true" => return true,
            _ => {}
        }
    }
    fs::read_to_string("/proc/net/route")
        .ok()
        .is_some_and(|t| has_non_loopback_ipv4_route(&t))
        || fs::read_to_string("/proc/net/ipv6_route")
            .ok()
            .is_some_and(|t| has_non_loopback_ipv6_route(&t))
}

pub fn has_non_loopback_ipv4_route(proc_net_route: &str) -> bool {
    proc_net_route.lines().skip(1).any(|line| {
        let mut cols = line.split_whitespace();
        let (Some(iface), Some(_), Some(_), Some(flags)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            return false;
        };
        iface != "lo" && u32::from_str_radix(flags, 16).is_ok_and(|f| f & 0x1 != 0)
    })
}

pub fn has_non_loopback_ipv6_route(proc_net_ipv6_route: &str) -> bool {
    proc_net_ipv6_route.lines().any(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        cols.len() >= 10
            && cols[9] != "lo"
            && u32::from_str_radix(cols[8], 16).is_ok_and(|f| f & 0x1 != 0)
    })
}

pub struct LinuxBgOps {
    app_id: String,
    dev: bool,
    exe_path: Option<PathBuf>,
}

fn berr(code: &'static str, msg: impl Into<String>) -> ServiceError {
    ServiceError::new(code, msg)
}

fn schedule_err(e: impl Into<String>) -> ServiceError {
    berr("E_UNAVAILABLE", e)
}

impl DesktopBgOps for LinuxBgOps {
    fn thread_name(&self) -> &'static str {
        "exact-linux-bg"
    }

    fn availability(&self) -> (&'static str, String) {
        let test_override = std::env::var("EXACT_SYSTEMD_USER_DIR")
            .ok()
            .is_some_and(|s| !s.is_empty());
        if test_override || systemctl_user_running() {
            ("system-relaunch", String::new())
        } else {
            (
                "unavailable",
                "systemd --user is not running on this machine".into(),
            )
        }
    }

    fn schedule(&self, spec: &BgTaskSpec<'_>) -> Result<(), ServiceError> {
        let (dir, test_override) = systemd_user_dir().map_err(schedule_err)?;
        if !test_override && !systemctl_user_running() {
            return Err(schedule_err(
                "systemd --user is not running; background timers require a systemd user session",
            ));
        }
        fs::create_dir_all(&dir)
            .map_err(|e| berr("E_IO", format!("mkdir {}: {e}", dir.display())))?;
        let exe = self
            .exe_path
            .clone()
            .or_else(|| std::env::current_exe().ok())
            .ok_or_else(|| schedule_err("cannot determine app executable path"))?;
        let base = systemd_unit_base(&self.app_id, self.dev, spec.task_id, spec.one_shot);
        let (svc, tmr) = render_systemd_units(
            &self.app_id,
            &exe,
            spec.task_id,
            spec.source,
            spec.earliest_ms,
            spec.one_shot,
            spec.req_net,
            spec.req_power,
        )?;
        for (ext, text) in [("service", svc), ("timer", tmr)] {
            fs::write(dir.join(format!("{base}.{ext}")), text)
                .map_err(|e| berr("E_IO", format!("write {base}.{ext}: {e}")))?;
        }
        if !test_override {
            let timer_name = format!("{base}.timer");
            // `start` leaves a timer that has fired, or that waits for another time, as it is.
            let action: &[&str] = if spec.one_shot {
                &["restart", &timer_name]
            } else {
                &["enable", "--now", &timer_name]
            };
            run_systemctl(&["daemon-reload"])
                .and_then(|()| run_systemctl(action))
                .map_err(schedule_err)?;
        }
        Ok(())
    }

    fn remove(&self, task_id: &str) -> Result<(), ServiceError> {
        let (dir, test_override) = systemd_user_dir().map_err(|w| berr("E_IO", w))?;
        let live = !test_override && systemctl_user_running();
        let mut removed = false;
        for one_shot in [false, true] {
            let base = systemd_unit_base(&self.app_id, self.dev, task_id, one_shot);
            let timer = format!("{base}.timer");
            if live {
                let _ = run_systemctl(&["disable", "--now", &timer]);
            }
            removed |= fs::remove_file(dir.join(&timer)).is_ok();
            removed |= fs::remove_file(dir.join(format!("{base}.service"))).is_ok();
        }
        if live && removed {
            let _ = run_systemctl(&["daemon-reload"]);
        }
        Ok(())
    }
}

/// Per-session Linux systemd user-timer background scheduler with an off-thread FIFO worker (P12).
pub type LinuxSystemdBackgroundBackend = DesktopBgBackend<LinuxBgOps>;

impl LinuxSystemdBackgroundBackend {
    pub fn new(grants: &str, app_id: String, dev: bool, exe_path: Option<PathBuf>) -> Self {
        Self::from_ops(
            grants,
            LinuxBgOps {
                app_id,
                dev,
                exe_path,
            },
        )
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn b4_systemd_units_escape_directives_percent_dollar_power_and_network() {
        let exe = Path::new("/opt/my%app/$bin/exact");
        let (svc, tmr) = render_systemd_units(
            "com.example.demo\nInjected=1",
            exe,
            "task\nExecStart=/bin/evil",
            "bgSync",
            Some(30_000),
            false,
            true,
            true,
        )
        .unwrap();
        assert!(
            !svc.contains("\nInjected=1") && !svc.contains("\nExecStart=/bin/evil"),
            "{svc}"
        );
        assert!(
            !tmr.contains("\nInjected=1") && !tmr.contains("Persistent=true"),
            "{tmr}"
        );
        assert!(
            svc.contains(
                r#"ExecStart="/opt/my%%app/$$bin/exact" --background "bgSync" --require-network"#
            ) && svc.contains("ConditionFileIsExecutable=/opt/my%%app/$bin/exact\n")
                && svc.contains("ConditionACPower=true\n")
                && !svc.contains("After=network-online.target")
                && svc.contains("RestartForceExitStatus=75\n")
                && !svc.contains("Restart=on-failure"),
            "{svc}"
        );
        assert!(render_systemd_units(
            "com.ex",
            exe,
            "s",
            "bg\nEvil=1",
            Some(30_000),
            false,
            false,
            false
        )
        .is_err());
        let lo = "Iface\tDestination\tGateway\tFlags\nlo\t0000007F\t00000000\t0001\n";
        let eth = format!("{lo}eth0\t00000000\t0102A8C0\t0003\n");
        assert!(!has_non_loopback_ipv4_route(lo) && has_non_loopback_ipv4_route(&eth));
    }
}
