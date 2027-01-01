//! What an app's packages can share with an installed host or a build cache, and what they sign.
use super::*;

impl Packages {
    pub fn macos_icloud(&self, id: &str, development: bool) -> BTreeMap<String, serde_json::Value> {
        let mut signed = BTreeMap::new();
        for (name, container) in &self.signing_grants {
            Entitlements::add_grant(&mut signed, name, id, container.as_deref(), development);
        }
        signed
    }

    pub fn refuses_dev_host(&self) -> bool {
        self.apple_sign_in
            || local::ICLOUD_GRANTS
                .iter()
                .any(|name| self.signing_grants.contains_key(*name))
    }

    /// A Mac app needs a provisioning profile for these entitlements.
    pub fn needs_profile(&self) -> bool {
        self.refuses_dev_host()
            || self.passkey_domain.is_some()
            || self
                .declared_widgets()
                .is_some_and(|w| w.requires_secrets())
    }

    pub fn measures_native_views(&self) -> bool {
        self.may_supply(super::super::calls::supplies_measurement)
    }

    pub fn can_reuse_host(&self) -> bool {
        !self.providers.is_empty() && self.can_register() && !self.launches()
    }

    pub(super) fn can_register(&self) -> bool {
        !self.slots && self.mac_widgets.is_none() && !self.temporary_files
            && !self.mac_viewers && !self.launch_file
            && !self.playback_level
            // The host imports the provider for the path of a tap.
            && !self.reminder_paths && !self.notification_shows && !self.push_wakes
            // The app links the coordinator that this module reaches.
            && !self.has_module("ExactBackground")
            && !self.has_module("ExactCalls")
            && !self.has_module("ExactLoginItem")
            && self.push_handlers.is_empty()
            && self.spotlight.is_none()
            && self.legacy.is_empty()
            && self.legacy_root.is_none()
    }

    pub(in crate::build) fn has_swift_packages(&self) -> bool {
        self.graph.has_packages()
    }

    /// Whether the link takes the packages' files from these folders alone. A Swift package, a
    /// Rust module or the `#include` of a shader can name files that neither folder has.
    pub(in crate::build) fn reads_only(&self, folders: &[&Path]) -> bool {
        let inside = |path: &PathBuf| folders.iter().any(|folder| path.starts_with(folder));
        self.shares_compiler_work()
            && self.graph.shaders.is_empty()
            && self.providers.iter().all(|provider| {
                provider.library.is_none()
                    && inside(&provider.directory)
                    && provider.sources.iter().all(inside)
            })
    }

    /// SwiftPM keeps its own checkout and build directory with the app.
    pub fn shares_compiler_work(&self) -> bool {
        self.legacy.is_empty() && self.legacy_root.is_none() && !self.graph.has_packages()
    }
}
