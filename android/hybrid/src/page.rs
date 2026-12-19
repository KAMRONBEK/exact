//! The app's own window going to the background and returning, as `exactPage()` reads it
//! (`visibilityState`, `hasFocus`).
use crate::Session;
use exact_engine_api::Verdict;

impl Session {
    /// Publishes whether the activity is started and its window focused. Returns `true` when
    /// the engine accepted the sample, so the caller presents what changed.
    pub fn set_window_visibility(
        &mut self,
        focused: bool,
        hidden: bool,
        loader_now_ms: u64,
    ) -> bool {
        if self.engine.set_window_visibility(focused, hidden) != Verdict::Accepted {
            return false;
        }
        self.pump_loader(loader_now_ms);
        true
    }
}
