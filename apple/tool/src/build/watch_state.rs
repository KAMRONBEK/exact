//! The watch app that a build embeds, and the phone's half of `watch.sync` (LLP 1172.016 E4).
use super::{BuildAction, Own, Selected};
use crate::Result;
use std::path::PathBuf;

impl Selected {
    /// An app that carries its own bundle id embeds its watch app and sends the declared states.
    pub(in crate::build) fn select_watch(
        &mut self,
        action: &BuildAction<'_>,
        manifest: &contract::Manifest,
    ) -> Result<()> {
        manifest.admit_watch_build()?;
        if !action.uses_app_id() {
            return Ok(());
        }
        self.watch = manifest.watch()?;
        let Some(entry) = self.watch.as_ref().filter(|entry| entry.syncs()) else {
            return Ok(());
        };
        manifest.admit_watch_sync(false)?;
        self.own.get_or_insert(Own::Core);
        self.config.uikit.watch_state = true;
        let app = manifest.json["app"]["id"].as_str();
        let app = app.ok_or("watch.sync needs an app id; set app.id in app.json")?;
        self.watch_state = Some((app.to_owned(), entry.sync.clone()));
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
        sources.push(crate::root().join("apple/watch/PhoneState.swift"));
        sources.push(crate::root().join("apple/watch/PhoneLink.swift"));
        let receive = &self.watch.as_ref().unwrap().watch_state;
        *registry += &format!(
            "extension AppDelegate {{\n\
             \x20 func application(\n\
             \x20   _ application: UIApplication,\n\
             \x20   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil\n\
             \x20 ) -> Bool {{\n\
             \x20   retainPhoneState(PhoneState(app: {app:?}, names: {names:?}, receive: {receive:?}), by: self)\n\
             \x20   return true\n\
             \x20 }}\n\
             }}\n"
        );
    }
}

#[cfg(test)]
#[path = "watch_state_tests.rs"]
mod tests;
