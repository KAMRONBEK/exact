//! Application function carrier trait for a display session (`Host`).
use crate::answer::Answer;
use exact_plan::Value;
#[cfg(any(
    feature = "app-http",
    feature = "saved-state",
    feature = "provider-images"
))]
use std::sync::Arc;

/// The app's own functions, which answer the sources its plan asks as calls.
pub trait Calls {
    /// A durable worker needs the final queued inputs and their replies before close.
    fn durable() -> bool
    where
        Self: Sized,
    {
        false
    }

    /// A cancellable queue can withdraw a retired call before writing it.
    fn cancellable() -> bool
    where
        Self: Sized,
    {
        false
    }

    fn cancel(&mut self, _key: u64) {}

    #[cfg(feature = "app-code")]
    fn call_bytes(&mut self, _source: &str, _args: &[u8], answer: Answer) -> Option<Answer> {
        Some(answer)
    }

    #[cfg(feature = "app-code")]
    fn poll(&mut self) {}

    #[cfg(feature = "app-code")]
    fn poll_frame(&mut self) {}

    #[cfg(feature = "app-code")]
    fn has_pending_latest_streams(&self) -> bool {
        false
    }

    #[cfg(feature = "app-code")]
    fn dev_nav_dir(&self) -> Option<&std::path::Path> {
        None
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, _active: bool) {}

    #[cfg(feature = "app-code")]
    fn attach_platform_main(&self, _hook: crate::app_code::DesktopPlatformMainHook) {}

    /// The streams that the app's package declares.
    #[cfg(feature = "event-streams")]
    fn event_streams(&self) -> Option<crate::event_streams::Declared> {
        None
    }

    /// A person picked a file, and `name` is these bytes of the window's `copy`.
    #[cfg(any(feature = "app-http", feature = "provider-images"))]
    fn picked(&self, _name: &str, _copy: &Arc<std::fs::File>, _bytes: std::ops::Range<u64>) {}

    /// The window has given up every file that a person picked.
    #[cfg(feature = "app-http")]
    fn revoke_files(&self) {}

    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn view_command(&self, _name: &str, _args: &[Value]) -> Option<crate::providers::ViewCommand> {
        None
    }

    /// The client that `dataActor` keeps for the window.
    #[cfg(feature = "data-actor")]
    fn actor(&mut self) -> Option<&mut crate::data_actor::Actor> {
        None
    }

    /// Attach the session and return the number of clicks queued for the first frame.
    #[cfg(feature = "reminder-clicks")]
    fn connect_reminders(&mut self, _window: crate::providers::Opener) -> usize {
        0
    }

    /// The window opens, so reminders can show without a call.
    #[cfg(feature = "reminders")]
    fn begin(
        &mut self,
        #[cfg(feature = "reminder-clicks")] _opener: crate::providers::reminders::Opener,
    ) {
    }

    #[cfg(feature = "reminders")]
    fn flush_reminders(&mut self) {}

    #[cfg(feature = "clipboard")]
    fn write_text(&self, _text: &str) {}

    /// Where the root's `persist` values are kept.
    #[cfg(feature = "saved-state")]
    fn settings(&self) -> Option<Arc<dyn exact_core_plan::RootSettings>> {
        None
    }

    /// Read once, before the first route opens.
    #[cfg(feature = "place")]
    fn place(&mut self) -> Option<crate::place::Read> {
        None
    }

    /// Answer the call, here or by moving `answer` to the thread that does the work. A
    /// function that would wait (for a device, a child process, the network) answers
    /// later, so that the display keeps drawing and taking keys meanwhile.
    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer);
}

impl Calls for () {
    fn call(&mut self, source: &str, _: &[Value], answer: Answer) {
        answer.give(Err(format!(
            "no function answers `{source}`; give the host the app's calls"
        )));
    }
}
