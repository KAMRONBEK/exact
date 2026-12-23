//! `setScheme` (LLP 1258.001 D3): the app's choice overrides the system's scheme.

use crate::Session;

/// Only an app that calls `setScheme` links this.
#[derive(Default)]
pub(crate) struct AppScheme {
    system_dark: bool,
    /// What the activity last took for its window.
    window_dark: Option<bool>,
}

impl Session {
    /// Remember the system's scheme and return the one the app draws in.
    pub(crate) fn choose_dark(&mut self, system_dark: bool) -> bool {
        self.app_scheme.system_dark = system_dark;
        match self.engine.app_scheme() {
            1 => false,
            2 => true,
            _ => system_dark,
        }
    }

    /// This turn or another window may have called `setScheme`.
    pub(crate) fn follow_app_scheme(&mut self) {
        self.set_dark(self.app_scheme.system_dark);
    }

    /// Return the scheme the app draws in, once for each change. A change waits for the
    /// delta that carries its colours.
    pub fn take_scheme(&mut self) -> Option<bool> {
        if self.pending_theme_refresh {
            return None;
        }
        let window = self.app_scheme.window_dark.replace(self.dark);
        (window != Some(self.dark)).then_some(self.dark)
    }
}

#[cfg(test)]
#[path = "app_scheme_tests.rs"]
mod tests;
