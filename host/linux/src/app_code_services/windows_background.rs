//! Windows Task Scheduler backend for compiled app-code background work (LLP 1279 step 5d, P12).
//!
//! Creates hidden per-user, dev-isolated scheduled tasks via [`exact_linux_api::bg_names`]
//! invoking `"<exe>" --background <source>` with `CREATE_NO_WINDOW` and `<Hidden>true</Hidden>`
//! so no window opens on the user's desktop (LLP 1197.001).

use super::{check_no_control_chars, BgTaskSpec, DesktopBgBackend, DesktopBgOps};
use exact_library_session::ServiceError;
pub use exact_linux_api::bg_names::{
    clean_app_schedules, list_windows_scheduled_tasks as list_app_scheduled_tasks,
    windows_task_folder, windows_task_name,
};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn clean_app_scheduled_tasks(app_id: &str, dev: bool) -> Result<usize, String> {
    clean_app_schedules(app_id, dev)
}

fn schtasks_program() -> String {
    std::env::var("EXACT_SCHTASKS_BIN")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "schtasks.exe".to_owned())
}

fn run_schtasks(args: &[&str]) -> Result<String, String> {
    let out = Command::new(schtasks_program())
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("schtasks.exe {}: {e}", args.join(" ")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let detail = if stderr.is_empty() {
        stdout.trim().to_owned()
    } else {
        stderr
    };
    Err(format!("schtasks.exe {} failed: {detail}", args.join(" ")))
}

pub fn probe_task_scheduler() -> Result<(), String> {
    run_schtasks(&["/?"]).map(|_| ())
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

fn format_utc_start_boundary(delay_secs: u64) -> String {
    let target = SystemTime::now()
        .checked_add(Duration::from_secs(delay_secs))
        .unwrap_or_else(SystemTime::now);
    let secs = target
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil date from Unix days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe as i64 + era * 400 + i64::from(m <= 2);
    format!(
        "{year:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub struct WindowsBgOps {
    app_id: String,
    dev: bool,
    exe_path: Option<PathBuf>,
}

impl DesktopBgOps for WindowsBgOps {
    fn thread_name(&self) -> &'static str {
        "exact-win-bg"
    }

    fn availability(&self) -> (&'static str, String) {
        match probe_task_scheduler() {
            Ok(()) => ("system-relaunch", String::new()),
            Err(why) => ("unavailable", why),
        }
    }

    fn schedule(&self, spec: &BgTaskSpec<'_>) -> Result<(), ServiceError> {
        check_no_control_chars("background source", spec.source)?;
        let exe = self
            .exe_path
            .clone()
            .or_else(|| std::env::current_exe().ok())
            .ok_or_else(|| {
                ServiceError::new("E_UNAVAILABLE", "cannot determine app executable path")
            })?;
        let tn = windows_task_name(&self.app_id, self.dev, spec.task_id, spec.one_shot);
        let delay_secs = (spec.earliest_ms.unwrap_or(60_000) / 1_000).max(60);
        let start_boundary = format_utc_start_boundary(delay_secs);
        let repetition = if spec.one_shot {
            String::new()
        } else {
            let mins = (delay_secs / 60).max(1);
            format!(
                "      <Repetition><Interval>PT{mins}M</Interval><StopAtDurationEnd>false</StopAtDurationEnd></Repetition>\r\n"
            )
        };
        let args = format!("--background \"{}\"", spec.source.replace('"', "\\\""));
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
             <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
               <RegistrationInfo><Description>Exact background task {} for {}</Description></RegistrationInfo>\r\n\
               <Triggers><TimeTrigger><StartBoundary>{start_boundary}</StartBoundary><Enabled>true</Enabled>\r\n\
             {repetition}\
               </TimeTrigger></Triggers>\r\n\
               <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\r\n\
               <Settings>\r\n\
                 <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
                 <DisallowStartIfOnBatteries>{}</DisallowStartIfOnBatteries>\r\n\
                 <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
                 <StartWhenAvailable>true</StartWhenAvailable>\r\n\
                 <RunOnlyIfNetworkAvailable>{}</RunOnlyIfNetworkAvailable>\r\n\
                 <Enabled>true</Enabled><Hidden>true</Hidden><ExecutionTimeLimit>PT10M</ExecutionTimeLimit>\r\n\
               </Settings>\r\n\
               <Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>\r\n\
             </Task>\r\n",
            xml_escape(spec.task_id),
            xml_escape(&self.app_id),
            spec.req_power,
            spec.req_net,
            xml_escape(&exe.to_string_lossy()),
            xml_escape(&args),
        );
        // Task Scheduler expects UTF-16LE with BOM when `encoding="UTF-16"` is declared.
        let mut utf16 = Vec::with_capacity(2 + xml.len() * 2);
        utf16.extend_from_slice(&[0xFF, 0xFE]);
        for u in xml.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let tmp_xml = std::env::temp_dir().join(format!(
            "exact-task-{}-{}.xml",
            std::process::id(),
            exact_linux_api::bg_names::encode_component(spec.task_id)
        ));
        fs::write(&tmp_xml, &utf16)
            .map_err(|e| ServiceError::new("E_IO", format!("write task XML: {e}")))?;
        let xml_str = tmp_xml.to_string_lossy().into_owned();
        let res = run_schtasks(&["/Create", "/TN", &tn, "/XML", &xml_str, "/F"]);
        let _ = fs::remove_file(&tmp_xml);
        res.map(|_| ())
            .map_err(|e| ServiceError::new("E_UNAVAILABLE", e))
    }

    fn remove(&self, task_id: &str) -> Result<(), ServiceError> {
        for one_shot in [false, true] {
            let tn = windows_task_name(&self.app_id, self.dev, task_id, one_shot);
            let _ = run_schtasks(&["/Delete", "/TN", &tn, "/F"]);
        }
        Ok(())
    }
}

/// Per-session Windows Task Scheduler background backend with an off-thread FIFO worker (P12).
pub type WindowsTaskSchedulerBackend = DesktopBgBackend<WindowsBgOps>;

impl WindowsTaskSchedulerBackend {
    pub fn new(grants: &str, app_id: String, dev: bool, exe_path: Option<PathBuf>) -> Self {
        Self::from_ops(
            grants,
            WindowsBgOps {
                app_id,
                dev,
                exe_path,
            },
        )
    }
}
