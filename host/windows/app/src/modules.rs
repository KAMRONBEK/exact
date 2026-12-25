//! What the program of an app with native modules links (LLP 1271.008).
use crate::{App, Plan, Standard};
pub use exact_windows::modules::{Context, Fields, Json, Package, Sender, Service};
use exact_windows::modules::{Services, SessionGrants, Target};
pub use exact_windows_api::Runner;
use std::path::PathBuf;
/// The Win32 calls that a provider can make.
#[cfg(windows)]
pub use windows_sys;

/// Add `packages` to the page that this program was built for. Each package keeps
/// its files in a folder of its own under `folder`.
pub fn link(
    identity: &'static str,
    packages: fn() -> Result<Vec<Package>, String>,
    folder: impl FnOnce(&App) -> Option<PathBuf>,
) -> impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String> {
    move |app, plan, page| {
        if app.providers.as_deref() != Some(identity) {
            return Err(
                "app.exact was built with other native modules. Build the app again.".into(),
            );
        }
        let mut grants = SessionGrants::default();
        for grant in &app.grants {
            grants.allow_capability(grant);
        }
        let folder = folder(app);
        if let Some(artwork) = &mut page.artwork {
            std::sync::Arc::make_mut(artwork).folder = folder.clone();
        }
        let services = Services::start(
            plan,
            packages()?,
            grants,
            folder.as_deref(),
            Target::Windows,
        )?;
        page.modules = Some(services);
        Ok(())
    }
}

/// Whether the person works in a window of `process`.
#[cfg(windows)]
pub fn foreground(process: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut owner) };
    owner == process
}

/// There is no window here.
#[cfg(not(windows))]
pub fn foreground(_: u32) -> bool {
    false
}

/// The entry of the program that the build generates.
pub fn main(
    runner: Runner,
    identity: &'static str,
    packages: fn() -> Result<Vec<Package>, String>,
) {
    #[cfg(windows)]
    let folder = |app: &App| crate::window::folder(app).ok();
    #[cfg(not(windows))]
    let folder = |_: &App| None;
    crate::start(runner, link(identity, packages, folder));
}
