use exact_app::{platform, Error};

#[derive(Default)]
struct PlatformApp;

exact_app::export!(PlatformApp: probePlatform);

impl PlatformApp {
    async fn probe_platform(&self) -> Result<String, Error> {
        let (kind_name, val) = platform::main_thread(|p| {
            let k = match p.kind() {
                platform::PlatformKind::Hostless => "hostless",
                platform::PlatformKind::Ios => "ios",
                platform::PlatformKind::Macos => "macos",
                platform::PlatformKind::Android => "android",
                platform::PlatformKind::Windows => "windows",
                platform::PlatformKind::Linux => "linux",
                platform::PlatformKind::Web => "web",
                platform::PlatformKind::Watchos => {
                    assert!(p.watchos_application().is_some() && p.watchos_device().is_some());
                    "watchos"
                }
            };
            let _ = p.ios_window();
            let _ = p.android_activity();
            let _ = p.macos_window();
            let _ = p.windows_hwnd();
            let _ = p.linux_gtk_window();
            (k, 42i64)
        })
        .await?;
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        exact_app::blocking(|| {
            #[cfg(unix)]
            let status = std::process::Command::new("/usr/bin/true").status();
            #[cfg(windows)]
            let status = std::process::Command::new("cmd")
                .args(["/d", "/c", "exit", "0"])
                .status();
            match status {
                Ok(exit) if exit.success() => Ok(()),
                _ => Err(Error::code(
                    "process",
                    "The child did not exit successfully",
                )),
            }
        })
        .await??;
        Ok(format!("platform:{kind_name}:{val}"))
    }
}
