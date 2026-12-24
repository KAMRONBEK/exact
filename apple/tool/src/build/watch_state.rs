//! The phone's half of `watch.sync`, for the watchOS simulator trial (LLP 1172.016 E4).
use super::{BuildAction, Selected};
use crate::Result;
use std::path::PathBuf;

impl Selected {
    /// The trial's phone build sends the declared states. Another build says that it does not.
    pub(in crate::build) fn select_watch_state(
        &mut self,
        action: &BuildAction<'_>,
        manifest: &contract::Manifest,
    ) -> Result<()> {
        let states = manifest
            .watch()?
            .map(|watch| watch.sync)
            .unwrap_or_default();
        if states.is_empty() {
            return Ok(());
        }
        if !matches!(action, BuildAction::LinkSimulatorApp) {
            eprintln!("exact-apple-tool: this build leaves out the watch app and `watch.sync`; use the watchOS simulator trial's companion target");
            return Ok(());
        }
        let tasks = manifest.json["background_tasks"].as_array();
        reject_if!(tasks.is_some_and(|tasks| !tasks.is_empty()) =>
            "The watch trial cannot link background_tasks; remove them or watch.sync");
        self.config.watch_state = true;
        let app = manifest.json["app"]["id"].as_str();
        let app = app.ok_or("watch.sync needs an app id; set app.id in app.json")?;
        self.watch_state = Some((app.to_owned(), states));
        Ok(())
    }

    pub(in crate::build) fn link_watch_state(
        &self,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        let Some((app, names)) = &self.watch_state else {
            return;
        };
        sources.push(crate::root().join("host/trials/watchos/PhoneState.swift"));
        *registry += &format!(
            "extension AppDelegate {{\n\
             \x20 func application(\n\
             \x20   _ application: UIApplication,\n\
             \x20   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil\n\
             \x20 ) -> Bool {{\n\
             \x20   retainPhoneState(PhoneState(app: {app:?}, names: {names:?}), by: self)\n\
             \x20   return true\n\
             \x20 }}\n\
             }}\n"
        );
    }
}

#[cfg(test)]
#[path = "watch_state_tests.rs"]
mod tests;
