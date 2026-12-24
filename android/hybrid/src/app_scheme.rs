//! `setScheme` (LLP 1258.001 D3): the app's choice overrides the system's scheme.

use crate::Session;

/// Only an app that calls `setScheme` links this.
pub(crate) struct AppScheme {
    /// What viewport readers see, whatever the app draws in.
    pub(crate) system_dark: bool,
    /// What the activity last took for its window.
    window_dark: Option<bool>,
}

impl AppScheme {
    pub(crate) fn new(system_dark: bool) -> Self {
        Self {
            system_dark,
            window_dark: None,
        }
    }

    /// The window also draws in the palette. It repaints itself when it takes the scheme.
    #[cfg(exact_dynamic_colours)]
    pub(crate) fn show_again(&mut self) {
        self.window_dark = None;
    }
}

impl Session {
    /// Draw in the app's scheme. This turn or another window may have called `setScheme`.
    pub(crate) fn follow_app_scheme(&mut self) {
        let dark = match self.engine.app_scheme() {
            1 => false,
            2 => true,
            _ => self.app_scheme.system_dark,
        };
        if dark != self.dark {
            self.draw_in(dark);
        }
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
