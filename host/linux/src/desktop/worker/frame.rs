//! What the worker sends the window after a turn.
use super::*;

#[derive(Default)]
pub(in super::super) struct Frame {
    #[cfg(feature = "origin")]
    pub refusal: Option<Box<origin::startup::Prompt>>,
    #[cfg(feature = "signed-live")]
    pub step: Step,
    /// Such a frame carries nothing else.
    #[cfg(feature = "signed-live")]
    pub fonts: Option<fonts::Change>,
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    pub reload: bool,
    pub expedite: bool,
    /// The first frame asks GTK to track input even before a focus style mounts.
    pub watch_focus: bool,
    pub watch_keys: Option<bool>,
    /// The app asks when an element comes into view, or what is under a point.
    pub observed: bool,
    /// Whether it has pictures, which get their pixels once they are near the view.
    pub pictured: bool,
    #[cfg(feature = "providers")]
    pub view_commands: Vec<crate::providers::ViewCommand>,
    #[cfg(feature = "account")]
    pub screen: account::Screen,
    #[cfg(feature = "commands")]
    pub commands: commands::Bindings,
    #[cfg(feature = "commands")]
    pub unshown: Vec<forms::files::Unshown>,
    #[cfg(feature = "commands")]
    pub epoch: u64,
    /// Such a frame carries nothing else.
    #[cfg(feature = "commands")]
    pub ranges: Option<native::ranges::Ask>,
    #[cfg(feature = "tray")]
    pub status: Vec<tray::Item>,
    /// Such a frame carries nothing else.
    #[cfg(feature = "tray")]
    pub asked: Option<tray::Ask>,
    /// The ticket and the element of each motion that an action awaits. The window shows the
    /// revision that starts it. Such a frame carries nothing else.
    pub motions: Vec<(u32, u32)>,
    /// An action called `close()`. Such a frame carries nothing else.
    pub closes: bool,
    /// Ask GTK for a display tick (or hidden fallback) to flush compiled `latest-value` streams.
    /// Such a frame carries nothing else.
    #[cfg(feature = "app-code")]
    pub stream_frame: bool,
    /// Whether the window drops the selection of its paragraphs.
    #[cfg(feature = "commands")]
    pub unselect: bool,
    /// The app asked for the full screen, or for its window back. Such a frame carries
    /// nothing else.
    pub fill: Option<bool>,
    #[cfg(feature = "reader")]
    pub asks: Vec<(u32, crate::host::asks::Ask)>,
    #[cfg(feature = "videos")]
    pub seeks: Vec<(u32, f64)>,
    /// Such a frame carries nothing else.
    #[cfg(feature = "surfaces")]
    pub drawn: Vec<surface::Pass>,
    pub title: Option<String>,
    pub url: String,
    /// The visits of the page and of the dialog over it.
    pub visits: [u64; 2],
    pub live: Vec<(Target, bool, String)>,
    // None retains the presented ground. One native-endian RGB24 word fills the viewport.
    pub background: Option<Background>,
    #[cfg(feature = "uniform")]
    pub sheets: uniform::Sheets,
    pub size: (u32, u32),
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    pub projections: Vec<canvas::Layer>,
    pub controls: Vec<Control>,
    #[cfg(feature = "custom-sidebar")]
    pub has_sidebar: bool,
    /// The app can have a toolbar or a grid.
    pub groups: bool,
    pub layers: layers::Stack,
    pub lifted: Vec<motion::Lifted>,
    pub dialog: Option<Modal>,
    pub back: Option<u64>,
    #[cfg_attr(not(feature = "wayland-desktop"), allow(dead_code))]
    pub palette: paint::Palette,
    /// The scheme that the app chose for itself: dark or light.
    pub pin: Option<bool>,
    pub edit: u64,
    pub receipt: Receipt,
    pub parts: HashMap<u32, exact_core_engine::ReorderPart>,
    /// The order in which Tab visits the page.
    pub order: Vec<(u32, places::Span)>,
    /// The nodes in closed disclosures, each with the button that opens it.
    pub folded: HashMap<u32, u32>,
    /// The elements around a box with an exit that have left the scene.
    pub lost: Vec<motion::Element>,
    pub details: details::Details,
    pub actions: actions::Actions,
    pub active: Vec<active::Active>,
    pub blur: Option<crate::host::Editor>,
    pub aim: Vec<(u32, crate::host::Aimed)>,
}

#[cfg(feature = "app-code")]
pub(in crate::desktop) fn schedule_stream_frame(window: &Window, input: &Sender<Action>) {
    let tx = input.clone();
    if window.is_mapped() && window.is_visible() {
        window.add_tick_callback(move |_, _| {
            let _ = tx.send(Action::StreamFrame);
            glib::ControlFlow::Break
        });
    } else {
        glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            let _ = tx.send(Action::StreamFrame);
        });
    }
}
