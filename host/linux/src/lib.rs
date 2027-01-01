//! The Linux host (LLP 1231): one session's scene painted in whole pixels, into a frame
//! with no display or onto a Wayland surface, and driven by a keyboard, a keypad, a
//! pointer or a finger. What one device's system gives its apps (a keypad's table, an
//! on-screen keyboard, the background) the app gives the host.
//!
//! The Windows CPU trial uses the same display without the Wayland surface (LLP 1197).

/// Keep each desktop binary's provider selection local to its entry point.
/// Only Linux resolves the presenter and its platform dependencies.
#[cfg(feature = "desktop")]
#[macro_export]
macro_rules! desktop_main {
    ($launch:expr) => {
        #[cfg(target_os = "linux")]
        fn main() -> Result<(), String> {
            if $crate::desktop::try_headless_background()? {
                return Ok(());
            }
            $launch
        }

        #[cfg(not(target_os = "linux"))]
        fn main() -> Result<(), String> {
            Err("Linux x86-64 required".into())
        }
    };
}

#[cfg(feature = "web-links")]
mod address;
pub mod answer;
#[cfg(feature = "app-code")]
pub mod app_code;
#[cfg(feature = "app-code")]
pub mod app_code_services;
#[cfg(feature = "app-http")]
pub mod app_files;
#[cfg(feature = "app-http")]
pub mod app_http;
#[cfg(feature = "pointing")]
pub mod bars;
#[cfg(feature = "data-actor")]
pub mod data_actor;
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub mod desktop;
#[cfg(any(
    feature = "key-releases",
    all(target_os = "linux", feature = "desktop")
))]
mod downs;
#[cfg(feature = "event-streams")]
pub mod event_streams;
#[cfg(any(
    feature = "focus-groups",
    all(target_os = "linux", feature = "desktop")
))]
mod focus_group;
#[cfg(any(feature = "toggles", all(target_os = "linux", feature = "desktop")))]
pub mod folder;
pub mod font;
pub mod frame;
pub mod host;
#[cfg(any(
    feature = "loopback",
    feature = "web-reads",
    feature = "app-http",
    feature = "event-streams",
    feature = "world-models",
    all(target_os = "linux", feature = "http-tls")
))]
#[cfg_attr(feature = "world-models", allow(dead_code))]
mod http_agent;
#[cfg(all(test, feature = "web-writes"))]
mod http_tests;
#[cfg(any(test, feature = "script-worker"))]
mod idle;
pub mod keymap;
pub mod keys;
#[cfg(feature = "app-code-http")]
pub mod library_http;
#[cfg(any(
    feature = "linked-queries",
    all(target_os = "linux", feature = "queries")
))]
pub mod live;
#[cfg(any(feature = "web-writes", all(target_os = "linux", feature = "local")))]
pub mod local;
mod navigation;
pub mod paint;
#[cfg(all(target_os = "linux", any(feature = "camera", feature = "login-item")))]
mod portal;
#[cfg(any(test, feature = "services"))]
pub mod providers;
#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
pub mod reads;
#[cfg(all(
    feature = "loopback",
    not(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))
))]
mod reads;
#[cfg(all(target_os = "linux", any(feature = "desktop", feature = "frames")))]
mod shaped;
#[cfg(any(feature = "pointing", all(target_os = "linux", feature = "desktop")))]
mod snap;
#[cfg(feature = "sound-turns")]
mod sounds;
#[cfg(any(
    feature = "app-surfaces",
    all(target_os = "linux", feature = "surfaces")
))]
#[path = "desktop/surface/thread.rs"]
pub mod surface_worker;
#[cfg(any(feature = "pull-refresh", feature = "gtk-refresh"))]
mod travel;
#[cfg(feature = "loopback")]
pub use reads::Loopback;
#[cfg(feature = "loopback-stream")]
mod ndjson;
#[cfg(feature = "loopback-stream")]
pub use exact_core_link::PostStream;
#[cfg(feature = "place")]
pub mod place;
#[cfg(any(
    feature = "web-writes",
    all(target_os = "linux", any(feature = "sends", feature = "local"))
))]
pub mod record;
pub mod remote;
#[cfg(all(target_os = "linux", feature = "region-provider"))]
pub mod samples;
#[cfg(any(feature = "web-writes", all(target_os = "linux", feature = "sends")))]
pub mod sends;
#[cfg(all(target_os = "linux", any(test, feature = "desktop")))]
mod settings;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod wayland;
#[cfg(feature = "script-worker")]
pub mod worker;
#[cfg(feature = "world-models")]
pub mod world_models;

#[cfg(feature = "web-links")]
pub use address::web_address;
pub use answer::{Answer, HttpAnswer, Typed};
#[cfg(feature = "native-fields")]
pub use exact_core_engine::EditorCommand;
#[cfg(feature = "desktop-audio")]
pub use exact_core_engine::{AudioEvent, AudioTrack, VideoPart};
#[cfg(any(feature = "native-fields", feature = "range-text"))]
pub use exact_core_engine::{ReplacementSelection, TextReplacement};
pub use exact_engine_api::PointerType;
pub use frame::{Frame, Picture, Rect};
#[cfg(all(target_os = "linux", feature = "frames"))]
pub use host::frames;
#[cfg(feature = "headless")]
pub use host::headless;
pub use host::{After, Calls, Host, Http, Keyboard, Leave, Pictures, Search, TOUCH_SLOP};
pub use keys::{Held, Key, Keys};
pub use paint::Painted;
pub use remote::Direction;

/// With animations off, a list that ends is over at once, and an endless one never starts.
#[cfg(any(feature = "motion", all(target_os = "linux", feature = "desktop")))]
fn end_at_once(animations: &mut exact_motion::Animations) {
    animations.0.retain(|a| a.end_time().is_finite());
    for animation in &mut animations.0 {
        (animation.duration, animation.delay) = (0., 0.);
    }
}

/// A state change can draw the same revision again with a new target.
#[cfg(any(
    test,
    feature = "motion",
    all(target_os = "linux", feature = "desktop")
))]
fn skip_transitions(companion: &exact_core_engine::TerminalCompanion, previous: u64) -> bool {
    companion.revision != previous && companion.still_transitions()
}

/// Timing during projection and, for a drawn control, the list to restore afterwards.
/// The uniform renderer can change a hover or focus target without another projection.
#[cfg(any(test, all(target_os = "linux", feature = "desktop")))]
fn desktop_transitions(
    declared: &exact_motion::Transitions,
    skip: bool,
    drawn: bool,
) -> (exact_motion::Transitions, Option<exact_motion::Transitions>) {
    if skip && !declared.0.is_empty() {
        // The initial list keeps existing targets covered but starts no new transitions.
        (
            exact_motion::Transitions::initial(),
            drawn.then(|| declared.clone()),
        )
    } else {
        (declared.clone(), None)
    }
}
