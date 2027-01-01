//! One session on a display (LLP 1231 D2, D4): the engine driven through its doors, the
//! revision it published, and what only the host holds while that revision is shown,
//! which is the focus, each scroller's offset and a field's text as typed. A keyboard to
//! type on is in `typing`, and a pointer and a finger are in `pointer`.
//!
//! Input is aimed at the frame that was presented, and a revision is acknowledged only
//! once its frame has been handed to the display.

use crate::answer::{Answer, HttpAnswer, Mail, Mailbox, Typed};
use crate::font;
use crate::frame::{Frame, Picture, Rect};
use crate::keys::{chord_matches, Held, Key, Keys};
use crate::paint::{field_value, paint_with, scroll_limit, Control, Effect, Painted, View};
use crate::remote::{nearest, Direction};
#[cfg(feature = "hints")]
pub use exact_core_engine::terminal_menus::Binding;
use exact_core_engine::{Capability, CoreEngine, HostInputs, TerminalCompanion};
pub use exact_core_engine::{ExactApp, TerminalNodeMeta};
use exact_core_plan::{Admitted, IntoPlan, Links, StyleColumn};
use exact_engine_api::{
    Acknowledgement, CallFailureKind, Deadlines, Engine, Event, FailureKind, Reply, ScrollMotion,
    ScrollPosition, Verdict, Viewport,
};
use exact_plan::{Plan, Value};
use exact_scene::{flag, text::StyledPlatform, ClipRect, Kind, Snapshot};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(any(feature = "headless", feature = "frames"))]
mod admit;
#[cfg(feature = "artwork")]
pub mod artwork;
#[cfg(any(feature = "pages", feature = "reader"))]
pub(crate) mod asks;
mod calls;
pub use calls::Calls;
#[cfg(feature = "toggles")]
pub mod choosing;
#[cfg(feature = "text-cuts")]
mod cuts;
#[cfg(feature = "dialogs")]
mod dialogs;
#[cfg(feature = "drop-targets")]
mod drops;
#[cfg(feature = "native-fields")]
mod fields;
mod focus;
pub(crate) use focus::displayed;
#[cfg(all(
    feature = "status-item",
    feature = "kept-window",
    any(feature = "commands", feature = "toggles")
))]
pub(crate) use focus::opens_picker;
mod follow;
#[cfg(all(target_os = "linux", feature = "frames"))]
pub mod frames;
mod gestures;
#[cfg(feature = "focus-groups")]
mod groups;
#[cfg(feature = "headless")]
pub mod headless;
pub mod height;
mod http;
pub use http::Http;
#[cfg(all(target_os = "linux", feature = "desktop"))]
mod media;
pub mod menus;
#[cfg(feature = "motion")]
pub mod motion;
#[cfg(any(feature = "motion-ends", all(target_os = "linux", feature = "desktop")))]
#[path = "host/motion/ends.rs"]
pub(crate) mod motion_ends;
mod mount;
#[cfg(feature = "pointer-events")]
mod mouse;
#[cfg(feature = "pages")]
pub mod pages;
#[cfg(feature = "pointer-events")]
mod pan;
mod pictures;
#[cfg(feature = "pointing")]
pub mod pointing;
#[cfg(feature = "pull-refresh")]
pub mod pull;
#[cfg(feature = "field-ranges")]
pub mod ranges;
#[cfg(feature = "key-releases")]
mod releases;
#[cfg(feature = "scroll-rests")]
mod rests;
pub mod reveal;
pub(crate) mod scroll;
#[cfg(feature = "box-sizes")]
mod sizes;
#[cfg(all(target_os = "linux", feature = "signed-live"))]
pub(crate) use mount::Request;
#[cfg(feature = "status-item")]
pub mod bar;
pub(crate) mod pointer;
#[cfg(feature = "popover-actions")]
pub(crate) mod popovers;
#[cfg(feature = "share")]
mod share;
#[cfg(feature = "shortcut-menu")]
pub mod shortcut;
#[cfg(feature = "custom-sidebar")]
mod sidebar;
#[cfg(feature = "share")]
pub use share::{can_share, Share};
#[cfg(any(
    feature = "app-windows",
    all(target_os = "linux", feature = "commands")
))]
pub mod siblings;
mod stage;
#[cfg(feature = "status-item")]
pub mod status;
use stage::Aim;
mod typing;
#[cfg(feature = "native-fields")]
pub use typing::Offered;
#[cfg(any(
    feature = "contrast",
    feature = "desktop",
    feature = "frames",
    feature = "full-screen",
    feature = "kept-window",
    feature = "motion",
    feature = "place"
))]
mod window;
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) use media::{media_for, Media};
#[cfg(feature = "motion")]
pub use window::reduced_motion;
#[cfg(any(feature = "contrast", feature = "signed-live"))]
pub use window::turn;
#[cfg(any(feature = "desktop", feature = "frames"))]
pub(crate) use window::WindowFacts;

#[cfg(feature = "pointer-events")]
pub use mouse::{Button, DRAG};
#[cfg(feature = "pointer-events")]
pub use pan::{Pace, Place};
#[cfg(feature = "slider")]
pub use pointer::SliderValue;
pub use pointer::TOUCH_SLOP;

/// What a press asks another application to open.
#[cfg(feature = "web-links")]
pub enum Launch<'a> {
    Web(&'a str),
    File {
        path: &'a str,
        title: &'a str,
    },
    #[cfg(feature = "share")]
    Share(Box<Share>),
}

/// What the app does after a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// It stays in front.
    Stay,
    /// Back had no step left, and the system took the app nowhere ([`Host::leave_with`]):
    /// it ends.
    Leave,
    /// The app closes.
    Close,
}

/// The system's keyboard: asked with a title and the field's text, it gives what the
/// person typed once it is put away.
pub type Keyboard = Box<dyn FnMut(&str, &str, Typed)>;

/// What the system does when Back has no step left in the app: it says whether it took
/// the app to the background, where the app keeps running.
pub type Leave = Box<dyn FnMut() -> bool>;

/// The app's pictures: asked with an image's source, it gives the picture to show now,
/// or nothing to keep the one it gave last.
pub type Pictures = Box<dyn FnMut(&str) -> Option<Picture>>;

/// One focus interval on a mounted field. The same widget can be
/// focused again while a request to blur its previous edit is in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Editor {
    pub node: u32,
    pub generation: u32,
    pub serial: u64,
}

struct Editing {
    field: Editor,
    initial: Option<String>,
    changed: Option<String>,
}

/// What an action asks of a node it names.
#[derive(Debug, PartialEq, Eq)]
pub enum Aimed {
    Focus,
    Reveal(reveal::Align),
    /// Move a scroller by signed x and y distances, in finite float bits.
    ScrollBy([u32; 2]),
    /// Move a list as little as shows one of its rows, and the scrollers around the list.
    #[cfg(feature = "list-seek")]
    ScrollWithin(reveal::RowAim),
    #[cfg(feature = "commands")]
    Edit(exact_core_engine::EditorCommand),
    /// Open the picker of a control.
    #[cfg(feature = "commands")]
    Picker,
}

/// Say in the log why a `format` changes nothing.
#[cfg(feature = "commands")]
pub(crate) fn unformatted(edit: &exact_core_engine::EditorCommand, why: &str) {
    if let exact_core_engine::EditorCommand::Format(words) = edit {
        eprintln!("`format` with {:?} changes nothing. {why}", words[0]);
    }
}

/// Why a `format` with this id is dropped.
#[cfg(feature = "commands")]
pub(crate) const NO_MARKDOWN: &str = "No Markdown field with this id is open for editing.";

#[cfg(any(
    feature = "commands",
    feature = "desktop-audio",
    feature = "pages",
    feature = "range-text",
    feature = "native-fields",
    feature = "reader",
    feature = "videos"
))]
pub(crate) fn editor_node(scene: &TerminalCompanion, id: &str) -> Option<u32> {
    let mut nodes = scene
        .nodes
        .iter()
        .filter(|(_, m)| m.id.as_deref() == Some(id));
    let (&first, _) = nodes.next()?;
    nodes.next().is_none().then_some(first)
}

/// Of the stops given, each with its box, the one the focus moves to from a box in a
/// direction.
pub type Search = fn(Direction, Rect, &[(u32, Rect)]) -> Option<u32>;

/// A session's engine with the product's selections (`exact_core_engine::CoreEngine`).
pub struct Host<
    C: Calls = (),
    H: Http = (),
    const DATA: bool = true,
    const EDITS: bool = true,
    const ROUTES: bool = true,
    const SELECT: u32 = { u32::MAX },
> {
    pub(crate) engine: CoreEngine<DATA, EDITS, ROUTES, SELECT>,
    #[cfg(all(target_os = "linux", feature = "signed-live"))]
    pub(crate) delivery: Option<mount::Request>,
    windowed: bool,
    #[cfg(feature = "contrast")]
    desktop: stage::WindowColours,
    #[cfg(not(feature = "contrast"))]
    design: Option<Box<[u32; 2]>>,
    #[cfg(feature = "clear-ground")]
    clear: bool,
    /// A select whose list should open.
    #[cfg(feature = "toggles")]
    opened: Option<u32>,
    #[cfg(feature = "place")]
    place: Option<crate::place::Clock>,
    #[cfg(all(target_os = "linux", feature = "desktop", feature = "wall-clock"))]
    pub(crate) wall: Option<Box<crate::desktop::wall::Clock>>,
    #[cfg(all(target_os = "linux", feature = "activities"))]
    pub(crate) activities: Option<Box<crate::desktop::activity::Service>>,
    pub(crate) calls: C,
    #[cfg(feature = "copy-output")]
    copy: Option<Box<dyn Fn(&str)>>,
    #[cfg(feature = "web-links")]
    browse: Option<Box<dyn Fn(Launch<'_>)>>,
    /// The app's own choice, over the system's.
    #[cfg(feature = "web-links")]
    scheme: Option<bool>,
    #[cfg(feature = "text-export")]
    export: Option<Box<dyn Fn(&str, &str)>>,
    #[cfg(feature = "desktop-audio")]
    seek: Option<Box<dyn Fn(&crate::AudioTrack, f64)>>,
    http: H,
    #[cfg(feature = "loopback")]
    loopback: Option<Box<crate::Loopback>>,
    #[cfg(feature = "event-streams")]
    pub(crate) streams: Option<Box<crate::event_streams::Connections>>,
    /// What reaches the session from other threads, until a pass delivers it.
    pub(crate) mailbox: Arc<Mailbox>,
    #[cfg(feature = "paired-arrows")]
    defer_replies: bool,
    /// The calls asked and not yet answered, by the number each answer carries.
    asked: HashMap<u64, Capability>,
    calls_asked: u64,
    size: (u32, u32),
    snapshot: Snapshot,
    pub(crate) navigation: crate::navigation::Navigation,
    dark: bool,
    companion: TerminalCompanion,
    sheet: Option<Box<height::Sheet>>,
    pub(crate) menus: exact_core_engine::terminal_menus::Menus,
    #[cfg(feature = "popover-actions")]
    told: popovers::Told,
    /// Where the fields draw their text, in an app that opens a popover at a range of it.
    #[cfg(feature = "field-ranges")]
    ranges: Option<Box<ranges::Ranges>>,
    #[cfg(feature = "shortcut-menu")]
    shortcut: Option<Arc<shortcut::Shortcut>>,
    /// The buttons placed outside the page, in a plan that has one.
    #[cfg(feature = "status-item")]
    placed: Option<status::Placed>,
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) media: Option<Box<Media>>,
    #[cfg(feature = "artwork")]
    pub(crate) artwork: Option<Box<artwork::Artwork>>,
    /// What the texts were told, in an app with a `truncationchange` action.
    #[cfg(feature = "text-cuts")]
    cuts: Option<Box<exact_core_engine::Cuts>>,
    /// What the elements were told, in an app with a `resize` action.
    #[cfg(feature = "box-sizes")]
    sizes: Option<Box<exact_core_engine::Sizes>>,
    /// The keys that are down, in an app with a `keyup` action.
    #[cfg(feature = "key-releases")]
    releases: Option<Box<releases::Releases>>,
    /// The movement of the scrollers, in an app that hears it.
    #[cfg(feature = "scroll-rests")]
    rests: Option<Box<rests::Rests>>,
    /// The pulls and signs of an app with `refresh` or `refreshing`.
    #[cfg(feature = "pull-refresh")]
    pulls: Option<Box<pull::Pulls>>,
    /// The revision applied and not yet presented.
    unshown: Option<std::num::NonZeroU64>,
    awaiting_display: bool,
    /// The texts of `postMessage` from the turns up to the applied revision.
    #[cfg(feature = "surfaces")]
    pub(crate) messages: Vec<exact_core_engine::SurfaceMessage>,
    #[cfg(feature = "surface-snapshots")]
    captures: Vec<(u32, u32, Box<exact_core_engine::CanvasCapture>)>,
    presented: Option<Painted>,
    focus: Option<u32>,
    #[cfg(feature = "focus-groups")]
    last_stops: groups::LastStops,
    #[cfg(feature = "focus-groups")]
    typed_label: groups::TypedLabel,
    scroll: HashMap<u32, f32>,
    /// Each scroller's distance across from the start of its content. The engine reads one of the
    /// two axes, which [`CoreEngine::reports_scroll_x`] tells.
    #[cfg(feature = "pointing")]
    across: HashMap<u32, f32>,
    #[cfg(feature = "pointing")]
    pointing: pointing::Pointing,
    #[cfg(feature = "pointer-events")]
    mouse: mouse::Mouse,
    #[cfg(feature = "follow-end")]
    follow: follow::Follow,
    typed: HashMap<u32, String>,
    /// A `keydown` handler called `preventDefault()` in the turn just settled.
    prevented: bool,
    /// Input was posted that no turn has run yet.
    posted: bool,
    /// What actions asked of a node by name, until the revision that may hold it is applied.
    aimed: Vec<Aim>,
    #[cfg(feature = "providers")]
    pub(crate) view_commands: Vec<crate::providers::ViewCommand>,
    native_aim: Option<Vec<(u32, Aimed)>>,
    #[cfg(feature = "range-text")]
    replacement: Option<(u32, Box<crate::TextReplacement>)>,
    /// What actions asked of an `iframe`, with its `id`.
    #[cfg(any(feature = "pages", feature = "reader"))]
    asks: Vec<(String, asks::Ask)>,
    /// Where actions moved a video with `fastSeek`, with its `id`.
    #[cfg(feature = "videos")]
    seeks: Vec<(String, f64)>,
    #[cfg(feature = "sound-turns")]
    pub(crate) sounds: Box<crate::sounds::Sounds>,
    /// The web addresses that presses asked the GTK window to open.
    #[cfg(all(feature = "desktop", feature = "web-links"))]
    pub(crate) links: Vec<String>,
    #[cfg(feature = "pages")]
    entry: pages::Entry,
    editor: Option<Box<Editing>>,
    blur: Option<Editor>,
    closed: bool,
    /// Whether an action called `removeAllRanges()`.
    #[cfg(feature = "commands")]
    unselected: bool,
    /// Whether the app last asked to show its window or to hide it.
    #[cfg(feature = "kept-window")]
    asked_window: Option<bool>,
    /// The page that replaces one which a reminder names and the app no longer has.
    #[cfg(feature = "reminder-clicks")]
    start: Box<str>,
    /// Whether the app last asked to fill the display or to leave it.
    #[cfg(feature = "full-screen")]
    asked_screen: Option<bool>,
    /// What is presented no longer shows the session: a new frame is due.
    stale: bool,
    pub(crate) deliveries: u64,
    /// The focus search an arrow runs.
    search: Search,
    /// The app's pictures, and the one it last gave for each image source.
    pictures: Option<Pictures>,
    #[cfg(feature = "web-reads")]
    stills: bool,
    pub(crate) sampling: crate::frame::Sampling,
    given: HashMap<String, Picture>,
    /// The system's keyboard, where the system has one.
    keyboard: Option<Keyboard>,
    /// The text the system's keyboard opened on, while it is up.
    typing: Option<Box<typing::Asked>>,
    /// What the system does when Back has no step left.
    leave: Option<Leave>,
    /// Which keys the display's keyboard is, and the modifier keys held on it.
    keys: Keys,
    modifiers: u8,
    /// The focus is shown: a key put it there, or moved since a pointer did.
    ring: bool,
    /// How far a finger may drift from where it came down and still tap, in pixels.
    slop: f32,
    /// The control the pointer's button went down on.
    pressed: Option<u32>,
    /// A change of target cancels the click but leaves pointer capture intact.
    click_canceled: bool,
    clicks: Option<Box<pointer::Clicks>>,
    #[cfg(feature = "slider")]
    slider: Option<pointer::Slider>,
    #[cfg(feature = "places")]
    places: bool,
    #[cfg(feature = "dialogs")]
    dialogs: Option<Box<dialogs::Dialogs>>,
    /// The finger on the display.
    contact: Option<pointer::Contact>,
    #[cfg(feature = "custom-sidebar")]
    sidebar: Option<Box<sidebar::State>>,
}

#[cfg(feature = "loopback")]
impl<C: Calls, H: Http> Host<C, H> {
    pub fn loopback_with(&mut self, plan: &Arc<Plan>) -> Result<(), String> {
        self.loopback = Some(Box::new(crate::Loopback::open(plan)?));
        Ok(())
    }

    #[cfg(feature = "loopback-stream")]
    pub fn stream_with(
        &mut self,
        stream: crate::PostStream,
        interrupt: fn(&std::thread::JoinHandle<()>),
    ) -> Result<(), String> {
        let local = self
            .loopback
            .as_mut()
            .ok_or("a POST stream needs loopback")?;
        local.stream = Some(crate::ndjson::Streams::new(stream, interrupt));
        Ok(())
    }
}

impl<C: Calls, H: Http> Host<C, H> {
    #[cfg(all(target_os = "linux", feature = "reader"))]
    pub(crate) fn size_document(
        &mut self,
        measurement: crate::desktop::reader::Measurement,
    ) -> Result<(), String> {
        if measurement.apply(&mut self.engine)? {
            self.settle()?;
        }
        Ok(())
    }

    /// Boot `plan` at `url` on a display of `size` pixels, with links that admit any plan.
    /// A product boots with its own ([`Host::boot_product`]).
    pub fn boot(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
    ) -> Result<Self, String> {
        let links = exact_core_link::dynamic_window(StyleColumn::Neutral, true);
        Self::boot_product(plan, url, calls, http, size, links)
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub fn boot_product(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
        links: Links,
    ) -> Result<Self, String> {
        let platform = font::platform(&plan)?;
        Self::boot_measured(plan, url, calls, http, size, links, platform)
    }

    /// Use the toolkit's measurements when it draws the text and controls.
    pub fn boot_measured(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
        links: Links,
        platform: Box<dyn StyledPlatform>,
    ) -> Result<Self, String> {
        let mut host =
            Self::start_measured(plan, (1, url, |_| {}), calls, http, size, links, platform)?;
        host.settle()?;
        Ok(host)
    }

    /// The arguments of each mounted canvas, with its colours resolved like box backgrounds.
    #[cfg(feature = "app-surfaces")]
    pub fn shown_surfaces(&self) -> Vec<(u32, u32, String, Vec<u8>)> {
        self.engine
            .shown_surfaces_with(|node, colour| self.palette_at(node).surface_colour(colour))
    }

    #[cfg(feature = "app-surfaces")]
    pub fn surface_engine(&mut self) -> &mut CoreEngine<DATA, EDITS, ROUTES, SELECT> {
        &mut self.engine
    }

    #[cfg(feature = "surface-snapshots")]
    pub fn take_captures(&mut self) -> Vec<(u32, u32, Box<exact_core_engine::CanvasCapture>)> {
        std::mem::take(&mut self.captures)
    }

    #[cfg(feature = "app-surfaces")]
    pub fn surface_picture(&mut self, node: u32, generation: u32, picture: Option<Picture>) {
        let key = crate::paint::canvas_source(node, generation);
        if let Some(picture) = picture {
            self.given.insert(key, picture);
            self.stale = true;
        } else {
            self.stale |= self.given.remove(&key).is_some();
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn engine(&self) -> &CoreEngine<DATA, EDITS, ROUTES, SELECT> {
        &self.engine
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn provider(&self) -> &H {
        &self.http
    }

    /// Plain passive boxes have no entry. Use the snapshot for node membership.
    pub fn companion(&self) -> &TerminalCompanion {
        &self.companion
    }

    pub fn focus(&self) -> Option<u32> {
        self.focus
    }

    /// Number of locally held field drafts and scroll offsets (for retention checks).
    pub fn retained_counts(&self) -> (usize, usize) {
        (self.typed.len(), self.scroll.len())
    }

    /// Put the focus on `node`, or on nothing, as a page's `focus()` does.
    pub fn set_focus(&mut self, node: Option<u32>) {
        #[cfg(feature = "focus-groups")]
        self.leave_stop();
        #[cfg(feature = "dialogs")]
        self.start_tab_at(None);
        self.focus = node.filter(|&id| !self.inactive_pane(id));
        #[cfg(feature = "pages")]
        self.focus_moved(pages::At::Last);
        self.stale = true;
    }

    /// Replace the focus search, for a check that seeds another rule.
    pub fn search_with(&mut self, search: Search) {
        self.search = search;
    }

    /// The frame presented, which input is aimed at.
    pub fn presented(&self) -> Option<&Painted> {
        self.presented.as_ref()
    }

    /// Whether a frame is due: the session changed since the last one was presented.
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// Keep where each element is painted, while somebody reads the page.
    #[cfg(feature = "places")]
    pub fn keep_places(&mut self, keep: bool) {
        self.stale |= keep && !self.places;
        self.places = keep;
    }

    /// Bring an element into view.
    #[cfg(feature = "places")]
    pub fn show_node(&mut self, node: u32) {
        self.reveal(node);
    }

    /// Whether a person can use this element now.
    #[cfg(feature = "places")]
    pub fn usable(&self, node: u32) -> bool {
        self.enabled(node) && !self.inert(node)
    }

    /// Those of `nodes` that name buttons with `aria-actions`, with the mounted buttons.
    #[cfg(feature = "places")]
    pub fn access_actions(&self, nodes: impl Iterator<Item = u32>) -> Vec<(u32, Vec<u32>)> {
        self.companion.access_actions(&self.engine, nodes)
    }

    /// Whether an element of the app has `aria-actions`.
    #[cfg(feature = "places")]
    pub fn has_access_actions(&self) -> bool {
        exact_core_plan::access_actions(self.engine.plan())
    }

    /// Those of `nodes` that keep the focus while they name an active element.
    #[cfg(feature = "places")]
    pub fn active_descendants(
        &self,
        nodes: impl Iterator<Item = u32>,
    ) -> Vec<exact_core_engine::ActiveDescendant> {
        (self.companion).active_descendants(&self.snapshot, nodes)
    }

    /// Whether an element of the app has `aria-activedescendant`.
    #[cfg(feature = "places")]
    pub fn has_active_descendants(&self) -> bool {
        exact_core_plan::active_descendants(self.engine.plan())
    }

    /// Open or close the list of a field with `role="combobox"`, by the keys that such a field takes
    /// (https://www.w3.org/WAI/ARIA/apg/patterns/combobox/). The focus alone can open it.
    #[cfg(feature = "places")]
    pub fn unfold(&mut self, node: u32, open: bool) -> Result<(), String> {
        if open && self.focus() != Some(node) {
            self.set_focus(Some(node));
            return Ok(());
        }
        let key = if open { "ArrowDown" } else { "Escape" };
        self.tap_key(node, key)
    }

    /// Bring an app's own spinbutton to `to`, or as near as its arrow keys do.
    #[cfg(feature = "places")]
    pub fn spin(&mut self, node: u32, to: f64) -> Result<(), String> {
        let generation = self.live_generation(node);
        exact_core_engine::spin_to(to, |key| {
            if let Some(key) = key {
                self.tap_key(node, key)?;
            }
            // A frame can wait for the display, so `companion` may be behind.
            let live = self.engine.node_generation(node) == generation && self.usable(node);
            Ok(self.engine.spin_value(node).filter(|_| live))
        })
    }

    /// The node an author named with `id` or `testId`, in the applied revision.
    pub fn find(&self, name: &str) -> Option<u32> {
        self.companion.nodes.iter().find_map(|(&id, m)| {
            (m.id.as_deref() == Some(name) || m.test_id.as_deref() == Some(name)).then_some(id)
        })
    }

    /// The text of the node an author named `name`, as the applied revision holds it.
    pub fn text(&self, name: &str) -> Option<String> {
        let row = self.snapshot.row::<exact_scene::Text>(self.find(name)?);
        row.map(|(_, text)| text.clone())
    }

    /// The session's location.
    pub fn url(&self) -> String {
        self.engine.url()
    }

    /// The size of the window in layout pixels, including any sidebar.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Lay the session out again for a display of `size` pixels.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<(), String> {
        self.resize_scaled(size, 1.)
    }

    pub fn resize_scaled(&mut self, size: (u32, u32), text_scale: f32) -> Result<(), String> {
        if self.size != size {
            self.cancel_height()?;
        }
        self.set_viewport(size, text_scale)?;
        self.settle()
    }

    pub(crate) fn set_viewport(&mut self, size: (u32, u32), text_scale: f32) -> Result<(), String> {
        self.size = size;
        self.stale = true;
        let font = font::SIZE * text_scale;
        #[cfg(feature = "custom-sidebar")]
        if self.sidebar.is_some() {
            return self.layout_sidebar(font);
        }
        self.engine.resize(Viewport {
            font,
            ..viewport(size)
        });
        Ok(())
    }

    /// Run every turn that is ready, answer the calls and the HTTP work they release, do
    /// what their actions ask of the host, and apply the revision they publish, which is
    /// acknowledged when its frame is presented ([`Host::present`]). This is the one place
    /// that runs the engine: what posts input sets `posted` and leaves the turn to it.
    pub fn settle(&mut self) -> Result<(), String> {
        self.settle_from(false)
    }

    /// Settle after a frame is shown. A stream's values wait for the wake that they sent: each
    /// makes another frame due, and a fast sender would never let the display return.
    fn settle_shown(&mut self) -> Result<(), String> {
        self.settle_with(false, false, 0)
    }

    fn drain_input(&mut self) {
        while self.engine.run() != Verdict::Idle {
            if let Some(why) = self.engine.view_event_refusal() {
                eprintln!("{why}");
            }
        }
    }

    pub(crate) fn settle_from(&mut self, press: bool) -> Result<(), String> {
        self.settle_with(press, true, 0)
    }

    fn settle_with(&mut self, press: bool, streams: bool, clicks: usize) -> Result<(), String> {
        #[cfg(feature = "reminder-clicks")]
        let mut clicks = clicks;
        #[cfg(feature = "loopback-stream")]
        let mut _resume = None;
        let mut activated = press;
        for turn in 0..64 + clicks {
            let press = std::mem::take(&mut activated);
            self.drain_input();
            #[cfg(feature = "picture-cache")]
            self.observe_picture_account()?;
            // This display never replays old turns. Each can hold a whole field.
            self.engine.forget_turns(self.engine.next_turn_index());
            let mut calls: Vec<exact_engine_api::Call<Capability>> = self.engine.released_calls();
            #[cfg(not(feature = "loopback-stream"))]
            let work = self.engine.take_work();
            #[cfg(feature = "loopback-stream")]
            let work = match self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                Some(s) => s.release(&mut self.engine),
                None => self.engine.take_work(),
            };
            // The engine stops a retired stream when it hands out the cancelled work.
            #[cfg(feature = "event-streams")]
            let streams_run = self.streams.is_some();
            #[cfg(not(feature = "event-streams"))]
            let streams_run = false;
            if C::cancellable() || streams_run {
                for retired in self.engine.take_cancelled() {
                    // An action can cancel the call that it has just sent.
                    calls.retain(|call| call.capability.ticket() != retired);
                    self.asked.retain(|key, capability| {
                        if capability.ticket() != retired {
                            return true;
                        }
                        self.calls.cancel(*key);
                        false
                    });
                }
            }
            let called = !calls.is_empty();
            #[cfg(feature = "data-actor")]
            let called = self.run_actor(&mut calls, press, streams && turn == 0) || called;
            // No display of this host has a motion sensor.
            #[cfg(feature = "motion-answer")]
            let called = {
                let asked = self.engine.motion_target().is_some();
                while self.engine.motion_target().is_some() {
                    self.engine.answer_motion(Some(false));
                }
                asked || called
            };
            #[cfg(feature = "event-streams")]
            let called = self.run_streams() || called;
            #[cfg(all(feature = "clipboard", feature = "clipboard-read"))]
            if press {
                for write in self.engine.take_ordered_clipboard_writes() {
                    for call in &write.take_earlier(&mut calls) {
                        self.ask(call, true);
                    }
                    self.calls.write_text(&write.text);
                }
            }
            #[cfg(any(
                all(feature = "clipboard", not(feature = "clipboard-read")),
                feature = "copy-output"
            ))]
            if press {
                self.engine.take_clipboard_writes(|text| {
                    #[cfg(feature = "copy-output")]
                    if let Some(write) = &self.copy {
                        return write(text);
                    }
                    #[cfg(feature = "clipboard")]
                    self.calls.write_text(text);
                });
            }
            #[cfg(feature = "sound-turns")]
            self.take_sounds();
            let commands = self.engine.drain_terminal_commands();
            for call in &calls {
                // A completion in the next turn cannot reuse the initiating press.
                self.ask(call, press);
            }
            #[cfg(feature = "reminders")]
            self.calls.flush_reminders();
            #[cfg(feature = "app-code")]
            self.calls.poll();
            // What a function answered at once is here already; the rest arrives later.
            // A stream can send faster than the page settles, so each settling takes its
            // values once.
            let mail = self.take_mail(streams && (turn == 0 || clicks != 0));
            // A reply can precede a launch click. Only clicks advance the first frame.
            #[cfg(feature = "reminder-clicks")]
            if clicks != 0 {
                clicks = clicks.saturating_sub(Mail::launch_clicks(&mail));
            }
            self.deliveries += mail.len() as u64;
            let quiet = !called && work.is_empty() && commands.is_empty() && mail.is_empty();
            #[cfg(any(feature = "web-reads", feature = "reads"))]
            let pictures_only = !quiet
                && !called
                && commands.is_empty()
                && work.iter().all(|item| item.capability.picture.is_some())
                && mail
                    .iter()
                    .all(|item| matches!(item, Mail::Fetched(cap, _) if cap.picture.is_some()));
            for arrived in mail {
                match arrived {
                    #[cfg(feature = "loopback-stream")]
                    Mail::Records(batch) => {
                        if let Some(s) = self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                            _resume = s.deliver(&mut self.engine, batch);
                        }
                    }
                    #[cfg(feature = "event-streams")]
                    Mail::Streamed(id, heard) => self.hear_stream(id, heard),
                    Mail::Called(call, reply) => {
                        if let Some(capability) = self.asked.remove(&call) {
                            self.engine.deliver(&capability, Reply::Called(reply));
                        }
                    }
                    #[cfg(feature = "app-code")]
                    Mail::CalledTable(call, table) => {
                        if let Some(capability) = self.asked.remove(&call) {
                            self.engine.deliver(&capability, Reply::CalledTable(table));
                        }
                    }
                    #[cfg(feature = "app-code")]
                    Mail::Compiled(mail) => self.deliver_compiled(mail),
                    #[cfg(feature = "services")]
                    Mail::Sent(call, line) => self.publish(call, &line),
                    #[cfg(all(feature = "services", feature = "script-worker"))]
                    Mail::Read(call, read) => self.show_read(call, read),
                    #[cfg(all(test, not(feature = "services")))]
                    Mail::Sent(call, line) => drop((call, line)),
                    #[cfg(all(test, not(feature = "services"), feature = "script-worker"))]
                    Mail::Read(..) => {}
                    Mail::Fetched(capability, reply) => self.deliver_fetch(capability, reply),
                    #[cfg(any(feature = "queries", feature = "linked-queries"))]
                    Mail::Reread => {
                        self.engine.refresh_app_sources();
                    }
                    #[cfg(feature = "reminder-clicks")]
                    Mail::Reminder(path) => self.open_reminder(path),
                    #[cfg(feature = "reminder-clicks")]
                    Mail::ReminderClick(event) => {
                        self.asked_window = Some(true);
                        crate::providers::reminders::run(&event, |package, name, decode| {
                            let verdict = self.engine.module_activation(package, name, decode);
                            activated = verdict == exact_engine_api::Verdict::Accepted;
                            verdict
                        });
                    }
                    Mail::Typed(text) => {
                        self.typing = self.typing.take().zip(text).map(|(mut asked, text)| {
                            asked.reply = Some(text);
                            asked
                        });
                    }
                }
            }
            #[cfg(all(target_os = "linux", feature = "commands", feature = "sends"))]
            self.http.window_epoch(self.engine.seen_auth_epoch());
            #[cfg(feature = "loopback")]
            let single = press && work.len() == 1;
            for mut item in work {
                // Few workers send these requests, and a cancelled one keeps its worker. So no
                // server is asked to hold one, and a `live` read polls (LLP 1016.004 D2).
                if (item.headers.last()).is_some_and(|(k, v)| k == "Prefer" && v == "wait=7") {
                    item.headers.truncate(item.headers.len() - 2);
                }
                let limit = self.engine.request_limit(&item.capability);
                let answer = HttpAnswer::to(item.capability.clone(), limit, &self.mailbox);
                #[cfg(feature = "picture-cache")]
                if item.capability.picture.is_some() {
                    if let Some(exact_core_engine::HttpOwner::Resource(source)) =
                        self.engine.http_owner(&item.capability)
                    {
                        self.http.submit_picture(&item, answer, source);
                    }
                    continue;
                }
                #[cfg(feature = "loopback")]
                if let Some(local) = &mut self.loopback {
                    let owner = single
                        .then(|| self.engine.http_owner(&item.capability))
                        .flatten();
                    local.submit(&item, answer, owner);
                    #[cfg(feature = "post-attention")]
                    local.submitted(&item, |name| {
                        self.engine.slot_by_name(name) == Some(&Value::Bool(true))
                    });
                    continue;
                }
                self.http.submit(&item, answer);
            }
            self.http.dispatch(&|cap| self.engine.http_owner(cap));
            #[cfg(feature = "text-export")]
            if press {
                self.export_text(&commands);
            }
            #[cfg(feature = "web-links")]
            if press {
                self.preview_file(&commands);
                self.open_url(&commands);
            }
            #[cfg(feature = "share")]
            self.share(&commands);
            for (name, arguments) in commands {
                self.command(&name, &arguments);
            }
            // The action after an answer.
            self.obey();
            // A picture pass already requires another drain. Include ready replies
            // before taking a revision, without waiting for workers or a new wake.
            #[cfg(any(feature = "web-reads", feature = "reads"))]
            if pictures_only {
                continue;
            }
            if cfg!(feature = "reminder-clicks") && clicks != 0 {
                continue;
            }
            // `take` leaves later changes in the engine while a frame waits.
            let current = self.unshown.is_none() && !self.awaiting_display;
            self.take()?;
            if current {
                self.type_reply();
            }
            if quiet && !std::mem::take(&mut self.posted) {
                if self.unshown.is_none() && !self.awaiting_display {
                    self.show_dialogs();
                }
                #[cfg(feature = "dialogs")]
                {
                    self.follow_dialogs();
                    if let Some(dialogs) = &mut self.dialogs {
                        dialogs.closed.clear();
                    }
                }
                #[cfg(feature = "popover-actions")]
                if self.tell_popovers()? {
                    continue;
                }
                let gone = |focus: u32| self.snapshot.item(focus).is_none();
                if self.focus.is_some_and(gone) {
                    self.focus = None;
                }
                self.refresh();
                #[cfg(feature = "pull-refresh")]
                self.follow_refreshing();
                #[cfg(feature = "artwork")]
                if self.report_artwork()? {
                    continue;
                }
                return Ok(());
            }
        }
        Err("the session ran 64 passes without settling; check its resources and actions for one that asks again on every answer".into())
    }

    /// Apply the revision the engine has published, then do what actions asked of a node
    /// it may hold. While an applied revision waits for its frame the engine keeps what
    /// changes and publishes it as one revision once that frame is presented, so a call
    /// that returns here loses nothing: [`Host::present`] settles again.
    fn take(&mut self) -> Result<(), String> {
        if self.unshown.is_some() || self.awaiting_display {
            return Ok(());
        }
        let before = self.readings();
        self.engine
            .prepare_list_viewports_at(|node| {
                // Only a saved position beyond the old end needs restoring. A smaller
                // offset after measurement can be the same row under a shorter prefix.
                let list = before.iter().find(|list| list.node == node)?;
                (list.saved > list.most).then_some(list.saved.into())
            })
            .map_err(|v| format!("list viewport measurement failed: {v:?}"))?;
        // A projection admits only passive views with fixed membership
        // and metadata. A fallback takes a fresh companion in the same turn.
        let taken = if self.engine.presentation_offsets().is_some() {
            self.engine.take_revision()?.map(|rev| (rev, None))
        } else {
            self.engine
                .take_revision_with_display(Some(&self.companion))?
                .map(|(rev, meta)| (rev, Some(meta)))
        };
        #[cfg(feature = "focus-groups")]
        let stops = matches!(taken, Some((_, Some(_)))).then(|| self.hold_stops());
        #[cfg(feature = "dialogs")]
        let spot = taken.as_ref().and_then(|_| self.keep_spots());
        #[cfg(feature = "dialogs")]
        let visit = self.navigation.visit;
        if let Some((revision, companion)) = taken {
            self.restore_panes();
            let held = self
                .pressed
                .filter(|&node| !self.click_canceled && self.button(node));
            let tap = self.contact.and_then(|c| c.target);
            let [click, touch] = [held, tap].map(|target| {
                target.and_then(|node| {
                    self.snapshot
                        .item(node)
                        .map(|item| (node, item.node.generation))
                })
            });
            // Compare the displayed generation with the new one before applying the revision.
            if let Some(next) = &companion {
                self.typed.retain(|&node, _| {
                    let Some(meta) = next.nodes.get(&node) else {
                        return false;
                    };
                    meta.value.is_none()
                        && self.snapshot.item(node).is_some_and(|old| {
                            self.engine.node_generation(node) == Some(old.node.generation)
                                && (Kind::of(old.node.kind) != Some(Kind::File)
                                    || self.companion.node(node).and_then(|m| m.id.as_ref())
                                        == meta.id.as_ref())
                        })
                });
            }
            self.snapshot.apply(&revision)?;
            if let Some(companion) = companion {
                // A later turn can replace a route before GTK paints this revision.
                #[cfg(all(target_os = "linux", feature = "desktop"))]
                if let Some(media) = self.media.as_deref_mut() {
                    media.read(&self.engine)?;
                }
                let replaced = |(node, generation)| {
                    self.snapshot.item(node).map(|item| item.node.generation) != Some(generation)
                        || self.companion.nodes.get(&node).and_then(|m| m.id.as_ref())
                            != companion.nodes.get(&node).and_then(|m| m.id.as_ref())
                };
                self.click_canceled |= click.is_some_and(replaced);
                if let Some(contact) = &mut self.contact {
                    contact.canceled |= touch.is_some_and(replaced);
                }
                self.companion = companion;
                #[cfg(feature = "artwork")]
                self.follow_artwork()?;
                self.refresh_navigation();
            } else {
                self.companion.revision = revision.header.revision;
            }
            // Snapshot::apply accepts only a revision above the previous one, initially zero.
            self.unshown = std::num::NonZeroU64::new(revision.header.revision);
            #[cfg(feature = "custom-sidebar")]
            if self.sync_custom_sidebar()? {
                self.engine
                    .acknowledge(self.acknowledgement(revision.header.revision));
                self.unshown = None;
                self.posted = true;
            }
            self.follow_lists(&before);
            // A pinned end belongs to this frame. The last report can still describe the old end.
            #[cfg(feature = "follow-end")]
            self.place_followers();
            self.stale = true;
        } else {
            #[cfg(feature = "artwork")]
            self.repaint_artwork()?;
            #[cfg(all(target_os = "linux", feature = "desktop"))]
            {
                self.stale |= Media::follow(&mut self.media, &self.engine)?;
            }
        }
        self.apply_aims();
        #[cfg(feature = "focus-groups")]
        self.recover_stops(stops.unwrap_or_default());
        #[cfg(feature = "dialogs")]
        if let Some(spot) = spot {
            self.fix_focus(spot);
        }
        #[cfg(feature = "dialogs")]
        if self.navigation.visit != visit {
            self.leave_places();
        }
        #[cfg(any(
            feature = "commands",
            feature = "surface-snapshots",
            feature = "toggles"
        ))]
        {
            let commands = self.engine.take_host_commands();
            self.resolved_commands(commands);
        }
        Ok(())
    }

    /// Hand a call to the app's function, with the answer it is to give.
    fn ask(&mut self, call: &exact_engine_api::Call<Capability>, _activated: bool) {
        self.calls_asked += 1;
        self.asked.insert(self.calls_asked, call.capability.clone());
        let answer = Answer::to(self.calls_asked, self.mailbox.clone());
        #[cfg(feature = "share")]
        if call.source == exact_plan::SHARE_SEND {
            return self.send_share(&call.args, answer);
        }
        #[cfg(any(test, feature = "services"))]
        let answer = {
            let mut answer = answer;
            answer.activated = _activated;
            answer
        };
        #[cfg(feature = "script-worker")]
        let answer = answer.issued_for(call.target.clone(), call.capability.info().kind);
        #[cfg(feature = "app-code")]
        let Some(answer) = self.calls.call_bytes(&call.source, &call.args, answer) else {
            return;
        };
        let mut reader = exact_plan::bytes::Reader::new(&call.args);
        let decoded = match Value::decode(&mut reader) {
            Ok(value) => value,
            Err(e) => {
                let source = &call.source;
                let message = format!("the arguments of `{source}` do not decode: {e:?}");
                return answer.fail_or(Err(message), CallFailureKind::BadArguments);
            }
        };
        let args = match &decoded {
            Value::List(items) => items.as_ref(),
            value => std::slice::from_ref(value),
        };
        #[cfg(all(target_os = "linux", feature = "activities"))]
        let Some(answer) = crate::desktop::activity::dispatch(
            self.activities.as_deref_mut(),
            &call.source,
            args,
            answer,
        ) else {
            return;
        };
        #[cfg(feature = "providers")]
        if let Some(mut cmd) = self.calls.view_command(&call.source, args) {
            if self.view_commands.len() >= 32 {
                return answer.give(Err("too many pending Linux view commands".into()));
            }
            let unit = cmd.hold(answer);
            self.view_commands.push(cmd);
            self.stale = true;
            if let Some(answer) = unit {
                answer.give(Ok(Value::Unit));
            }
            return;
        }
        self.calls.call(&call.source, args, answer);
    }

    /// Call `wake` whenever something arrives for the session from another thread: the
    /// loop that shows the session wakes and settles it.
    pub fn wake_with(&self, wake: Box<dyn Fn() + Send>) {
        self.mailbox.wake_with(wake);
    }

    /// How many calls the app's functions have yet to answer.
    pub fn unanswered(&self) -> usize {
        self.asked.len()
    }

    fn acknowledgement(&self, revision: impl Into<u64>) -> Acknowledgement {
        Acknowledgement {
            session: self.snapshot.header.session,
            generation: self.snapshot.header.generation,
            revision: revision.into(),
        }
    }

    /// A keypad key acts on the presented frame. An open menu takes Back and Escape
    /// first. Otherwise a shown button whose `aria-keyshortcuts` names the key takes
    /// it and is pressed unless disabled. Next, `keydown` handlers from the focus up
    /// can call `preventDefault()` to suppress the keypad default.
    /// By default, an arrow moves focus, Ok presses the focused control or opens the
    /// system keyboard for a field, Back goes back one step and Escape dismisses a dialog.
    pub fn key(&mut self, key: Key) -> Result<After, String> {
        self.strike(key, false)
    }

    /// A key still held, repeating. A repeat is not a press: a button takes its key again
    /// and is not pressed again, and Ok, Back and Escape act once for one hold. An arrow
    /// keeps moving the focus.
    pub fn repeat(&mut self, key: Key) -> Result<After, String> {
        self.strike(key, true)
    }

    fn strike(&mut self, key: Key, repeat: bool) -> Result<After, String> {
        if matches!(key, Key::Back | Key::Named("Escape")) && self.menu_back(repeat) {
            #[cfg(feature = "popover-commands")]
            self.settle_popovers()?;
            return Ok(self.after());
        }
        if let Some(name) = key.name() {
            if self.heard(name, Held::default(), repeat, false, 0)? {
                return Ok(self.after());
            }
        }
        match key {
            Key::Arrow(direction) => {
                self.step(direction);
                self.settle()?;
            }
            _ if repeat => {}
            Key::Ok => match self.live_focus() {
                Some(field) if self.editable(field) => self.ask_keyboard(field),
                Some(focus) => self.press(focus)?,
                None => {}
            },
            Key::Back => {
                return match self.back()? {
                    After::Leave if self.leave.as_mut().is_some_and(|leave| leave()) => {
                        Ok(After::Stay)
                    }
                    after => Ok(after),
                }
            }
            Key::Named("Escape") if !self.companion.open_modals.is_empty() => return self.back(),
            Key::Named(_) => {}
        }
        Ok(self.after())
    }

    fn after(&self) -> After {
        match self.closed {
            true => After::Close,
            false => After::Stay,
        }
    }

    /// Whether another page or tab hides what starts at this node.
    pub fn hides(&self, node: u32) -> bool {
        self.navigation.hidden.contains(&node)
    }

    /// The tops of what the page itself does not show: dialogs, popovers, other pages and tabs, buttons that
    /// the system shows, and the sidebar.
    pub fn apart(&self) -> Vec<u32> {
        #[cfg(feature = "custom-sidebar")]
        let sidebar = self.sidebar.as_ref().and(self.companion.custom_sidebar());
        #[cfg(not(feature = "custom-sidebar"))]
        let sidebar = None;
        apart(&self.companion, &self.navigation, sidebar)
    }

    pub(crate) fn inert(&self, node: u32) -> bool {
        self.navigation.covered(&self.snapshot, node)
            || self.navigation.inert(&self.snapshot, &self.companion, node)
            || self.menus.hidden(&self.snapshot, &self.companion, node)
    }

    /// As `inert`, for the picker of a control. The dialog of a file input opens also while its
    /// `visibility` hides the input.
    #[cfg(any(feature = "commands", feature = "toggles"))]
    fn picker_inert(&self, node: u32) -> bool {
        if self.kind(node) != Some(Kind::File) {
            return self.inert(node);
        }
        self.navigation.buried(&self.snapshot, node)
            || self.navigation.inert(&self.snapshot, &self.companion, node)
            || self.menus.hidden(&self.snapshot, &self.companion, node)
    }

    pub fn title(&self) -> Option<&str> {
        self.companion
            .nodes
            .values()
            .find_map(|m| m.head_title.as_deref())
    }

    pub fn submit(&mut self, node: u32) -> Result<(), String> {
        if self.enabled(node) && !self.inert(node) {
            self.engine.terminal_submit(node)?;
            // Enter sends a form as a press on its button does.
            self.settle_from(true)?;
        }
        Ok(())
    }

    pub fn commands<K: Clone + Ord>(
        &self,
        normalize: impl Fn(&str) -> Option<K>,
    ) -> Vec<exact_core_engine::DesktopCommand<K>> {
        self.engine.desktop_commands(
            &self.snapshot,
            |node| !self.inert(node) && !self.companion.unseen(&self.snapshot, node),
            normalize,
        )
    }

    pub fn region(
        &self,
        node: u32,
        sites: &[exact_core_plan::remote::Site],
    ) -> Option<(usize, exact_core_plan::remote::Content<'_>)> {
        self.engine.terminal_region(node, sites)
    }

    pub(crate) fn finish_link(&mut self, fragment: Option<String>) -> Result<(), String> {
        if let Some(target) = fragment {
            self.aimed
                .push(Aim::Element(Aimed::Reveal(reveal::Align::FRAGMENT), target));
        }
        self.settle()
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn size_images(
        &mut self,
        sizes: &[exact_image_api::ImageSize],
    ) -> Result<(), String> {
        use exact_engine_api::Verdict;
        if !sizes.is_empty() {
            match self.engine.image_sizes(sizes) {
                Verdict::Accepted => self.settle()?,
                Verdict::Idle | Verdict::Dropped => (),
                verdict => return Err(format!("could not measure images: {verdict:?}")),
            }
        }
        Ok(())
    }

    /// Use `keyboard` as the system's keyboard: Ok on a field asks it for the field's text.
    pub fn keyboard_with(&mut self, keyboard: Keyboard) {
        self.keyboard = Some(keyboard);
    }

    /// Use `leave` as what the system does when a keypad's Back has no step left in the
    /// app. With none, or when it takes the app nowhere, the key reports [`After::Leave`].
    pub fn leave_with(&mut self, leave: Leave) {
        self.leave = Some(leave);
    }

    /// Transfer ordered focus, reveal and editor requests to the native presenter.
    pub fn take_native_aim(&mut self) -> Vec<(u32, Aimed)> {
        std::mem::take(self.native_aim.get_or_insert_with(Vec::new))
    }

    /// Back: an open dialog is dismissed, else the route goes back one entry, else the
    /// app has no step left to take.
    fn back(&mut self) -> Result<After, String> {
        if let Some(dialog) = self.companion.open_modals.last().cloned() {
            #[cfg(feature = "dialogs")]
            if !self.dismissible(&dialog, "closerequest") {
                return Ok(self.after());
            }
            self.close_dialog(&dialog, true)?;
            return Ok(self.after());
        }
        let before = self.engine.url();
        self.engine.post(Event::Back);
        self.settle()?;
        Ok(match self.engine.url() == before {
            true => After::Leave,
            false => self.after(),
        })
    }

    /// Make the session clock the host's, in milliseconds. A plan with a timer needs
    /// one before its first wake.
    pub fn lend_clock(&mut self, now_ms: Box<dyn FnMut() -> f64>) -> Result<(), String> {
        match self.engine.live_clock(now_ms) {
            Verdict::Accepted => Ok(()),
            verdict => Err(format!(
                "the engine refused the live clock ({verdict:?}); lend it once, after boot"
            )),
        }
    }

    /// Where the lent clock must read zero, when the app reads the date.
    #[cfg(feature = "place")]
    pub fn origin(&self) -> Option<std::time::Instant> {
        self.place.as_ref().map(|clock| clock.origin())
    }

    /// Tell the app when the system's date, zone or locale has changed.
    #[cfg(feature = "place")]
    pub fn follow_place(&mut self, told: bool) -> Result<(), String> {
        let Some(clock) = &mut self.place else {
            return Ok(());
        };
        if clock.changed(told)? {
            self.engine.update_host_facts(|facts| clock.apply(facts));
            self.settle()?;
        }
        Ok(())
    }

    /// When the session next needs a wake, on the lent clock; none while no timer is armed.
    pub fn deadline(&mut self) -> Option<f64> {
        self.engine.armed_deadline().map(|arm| arm.time.at_ms)
    }

    /// Whether any compiled `latest-value` stream has a buffered sample waiting for the next frame.
    #[cfg(feature = "app-code")]
    pub fn has_pending_latest_streams(&self) -> bool {
        self.calls.has_pending_latest_streams()
    }

    /// Flushes coalesced `latest-value` compiled stream samples on a display frame (LLP 1279 step 5c).
    #[cfg(feature = "app-code")]
    pub fn flush_latest_streams(&mut self) -> Result<(), String> {
        self.calls.poll_frame();
        self.settle()
    }

    /// The lent clock reads `now_ms`: run the timer that is due, if one is.
    pub fn wake(&mut self, now_ms: f64) -> Result<(), String> {
        if let Some(arm) = self
            .engine
            .armed_deadline()
            .filter(|arm| arm.time.at_ms <= now_ms)
        {
            self.engine.post_deadline(arm, now_ms);
            self.settle()?;
        }
        Ok(())
    }
}

/// See [`Host::apart`].
fn apart(
    companion: &TerminalCompanion,
    navigation: &crate::navigation::Navigation,
    sidebar: Option<u32>,
) -> Vec<u32> {
    let nodes = companion.nodes.iter().filter(|(&node, meta)| {
        // The button of a menu has the facts of a popover too, and belongs to the page.
        meta.popover.is_some() && companion.menu_root(node)
            || meta.semantic_tag.as_deref() == Some("dialog")
            || navigation.hidden.contains(&node)
            || sidebar == Some(node)
    });
    nodes.map(|(&node, _)| node).collect()
}

pub(crate) fn viewport(size: (u32, u32)) -> Viewport {
    Viewport {
        width: size.0 as f32,
        height: size.1 as f32,
        font: font::SIZE,
    }
}
