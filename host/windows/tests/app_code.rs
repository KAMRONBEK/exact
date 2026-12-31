//! Windows headless session test for compiled app code (`app.rs` and `app.c`, LLP 1279).
//! Reuses the shared `fixture.rs`, `fixture.c`, and `suite.rs`, compiles real Windows DLLs with
//! MSVC, and opens no window on the signed-in desktop.
#![cfg(windows)]

use display as exact_linux;
use exact_plan::Value;
#[cfg(feature = "shell")]
use exact_windows::Program;
use exact_windows::{Answer, Calls, Sources};

#[path = "../../linux/tests/app_code/step5c.rs"]
mod step5c;
#[path = "../../linux/tests/app_code/suite.rs"]
mod suite;

struct AdmitProbe {
    sources: Vec<String>,
}

impl Calls for AdmitProbe {
    fn call(&mut self, _: &str, _: &[Value], _: Answer) {}
}

impl Sources for AdmitProbe {
    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;

    fn answers(&self, name: &str) -> bool {
        self.sources.iter().any(|s| s == name)
    }
}

#[test]
fn windows_session_runs_app_rs_and_app_c_end_to_end() {
    suite::run_desktop_session(
        exact_library_build::Host::Windows,
        "windows",
        |plan, calls| {
            let probe = AdmitProbe {
                sources: vec![
                    "greeting".into(),
                    "slow".into(),
                    "fast".into(),
                    "burst".into(),
                    "spawnBg".into(),
                    "writeThenPanic".into(),
                    "sumOrders".into(),
                    "denied".into(),
                    "orders".into(),
                    "directTotal".into(),
                ],
            };
            assert!(calls.app_code.answers("greeting"));
            assert!(calls.app_code.answers("sumOrders"));
            #[cfg(feature = "shell")]
            Program::admit_with(plan.clone(), "/", &probe).unwrap();
            #[cfg(not(feature = "shell"))]
            let _ = (&plan, &probe);
        },
    );
}

#[test]
fn windows_session_runs_step5c_app_rs_and_app_c() {
    step5c::run_step5c_desktop_session(exact_library_build::Host::Windows, "windows");
}

#[test]
fn windows_platform_handles_windows_rs_compiles_with_cargo_toml() {
    use crate::exact_linux::{
        app_code::{AppCode, DesktopPlatformMainHook, PendingMainClosure},
        Host,
    };
    use std::{
        ffi::c_void,
        path::Path,
        sync::{mpsc, Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };

    let work_root = tempfile::tempdir().unwrap();
    let app_dir = tempfile::tempdir().unwrap();
    let app = app_dir.path();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap();

    let manifest = serde_json::json!({
        "app": { "id": "dev.exact.winrs.probe", "name": "WinRsProbe" }
    });
    std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        r#"[target.'cfg(windows)'.dependencies]
windows = { version = "0.62.2", features = ["ApplicationModel_DataTransfer", "Win32_Devices_Display", "Win32_Foundation", "Win32_Graphics_Gdi", "Win32_System_Power", "Win32_UI_Shell", "Win32_UI_WindowsAndMessaging"] }
"#,
    )
    .unwrap();
    // Reuse the workspace Cargo.lock so the build stays 100% offline on Windows.
    std::fs::copy(
        workspace.join("app-library/phone-check/Cargo.lock"),
        app.join("Cargo.lock"),
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"component App:
  resource probe = checkWin() as shape string else empty()
  view:
    text probe testId="probe"
"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.rs"),
        r#"use exact_app::{platform, Error};

#[derive(Default)]
struct WinRsApp;

exact_app::export!(WinRsApp: checkWin);

impl WinRsApp {
    async fn check_win(&self) -> Result<String, Error> {
        // Exercises real windows-rs (battery, brightness DDC/CI, and WinRT Share UI interop
        // signature) without opening any window or dialog on the signed-in desktop.
        platform::main_thread(|p| {
            use windows::ApplicationModel::DataTransfer::DataTransferManager;
            use windows::Win32::Devices::Display::{
                DestroyPhysicalMonitors, GetMonitorBrightness,
                GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
                SetMonitorBrightness, PHYSICAL_MONITOR,
            };
            use windows::Win32::Foundation::HWND;
            use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
            use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
            use windows::Win32::UI::Shell::IDataTransferManagerInterop;

            let mut power = SYSTEM_POWER_STATUS::default();
            let power_ok = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
            let hwnd = p.windows_hwnd().map(|h| HWND(h.as_ptr()));
            // Type-check SetMonitorBrightness and ShowShareUIForWindow without invoking UI.
            let _brightness_fn: unsafe fn(
                windows::Win32::Foundation::HANDLE,
                u32,
            ) -> i32 = SetMonitorBrightness;
            let _ = (
                DestroyPhysicalMonitors,
                GetMonitorBrightness,
                GetNumberOfPhysicalMonitorsFromHMONITOR,
                GetPhysicalMonitorsFromHMONITOR,
                MonitorFromWindow,
                MONITOR_DEFAULTTOPRIMARY,
                PHYSICAL_MONITOR::default(),
            );
            let _share_check = |w: HWND| -> windows::core::Result<()> {
                let interop = windows::core::factory::<
                    DataTransferManager,
                    IDataTransferManagerInterop,
                >()?;
                unsafe { interop.ShowShareUIForWindow(w) }
            };
            format!(
                "power={power_ok}:battery={}:hwnd={}",
                power.BatteryLifePercent,
                hwnd.map(|h| h.0 as usize).unwrap_or(0)
            )
        })
        .await
    }
}
"#,
    )
    .unwrap();

    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&app.join("app.contract"), "windows")
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("expected ordinary plan");
    };
    let plans = contract::app_code_plans(app, Some(&plan), Some("windows")).unwrap();
    let lib_path = work_root.path().join("winrs_probe.dll");
    exact_library_build::build_shared(
        app,
        &workspace,
        &work_root.path().join("build-winrs"),
        exact_library_build::Host::Windows,
        exact_toolchain_api::TARGET,
        &manifest,
        Some(&plans),
        false,
        &lib_path,
    )
    .expect("windows-rs Cargo.toml app must compile and link cleanly on Windows");

    let app_code = AppCode::open_file(
        &lib_path,
        None,
        &plan,
        false,
        exact_windows::app_code::AppIdentity::new(&plan.app_id, false),
    )
    .unwrap();
    let (ui_tx, ui_rx) = mpsc::channel::<PendingMainClosure>();
    let ui_thread = thread::spawn(move || {
        while let Ok(job) = ui_rx.recv() {
            job.run_windows(0x1234usize as *mut c_void);
        }
    });
    let ui_tx_arc = Arc::new(Mutex::new(ui_tx));
    let hook: DesktopPlatformMainHook = Arc::new(move |closure, done| {
        let _ = ui_tx_arc
            .lock()
            .unwrap()
            .send(PendingMainClosure::new(closure, done));
    });
    app_code.attach_platform_main(hook);

    let (tx, rx) = mpsc::channel();
    let mut host = Host::boot(plan, "/", app_code, (), (800, 600)).unwrap();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if let Some(text) = host.text("probe") {
            if text.starts_with("power=true:") && text.ends_with(":hwnd=4660") {
                eprintln!("windows-rs Cargo.toml probe OK: {text}");
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out: {:?}",
            host.text("probe")
        );
        let _ = rx.recv_timeout(Duration::from_millis(40));
    }
    drop(host);
    let _ = ui_thread.join();
}

#[test]
fn windows_app_rs_combines_with_rust_queries() {
    suite::run_queries_combine(exact_library_build::Host::Windows, "windows");
}

#[cfg(feature = "app-code-services")]
#[test]
fn windows_app_ts_and_package_compose_with_services() {
    step5c::run_app_ts_and_package_with_services(exact_library_build::Host::Windows, "windows");
}
