//! Windows presentation trial (LLP 1197 D1 and D4). One engine per window.
#[cfg(feature = "login-item")]
pub const LOGIN_ARGUMENT: &str = "--exact-login";

#[cfg(feature = "login-item")]
pub fn launched_at_login() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == LOGIN_ARGUMENT)
}

#[cfg(feature = "pull-refresh")]
pub use display::host::pull::Puller;
#[cfg(feature = "pointers")]
pub use display::host::Button;
use display::host::ExactApp;
#[cfg(feature = "tray")]
pub use display::host::{bar, status};
pub use display::paint::{self, Effect, Quad};
#[cfg(feature = "place")]
pub use display::place;
#[cfg(feature = "modules")]
pub use display::providers as modules;
#[cfg(feature = "picture-cache")]
pub use display::reads::Reads;
/// What an embedding gives a window that writes or keeps values.
#[cfg(feature = "storage")]
pub use display::{
    local::Local,
    record::Record,
    sends::{Notice, Sends, Service},
    Http,
};
pub use display::{Answer, Calls, Frame, Held, PointerType};
#[cfg(feature = "player")]
pub use display::{AudioEvent, AudioTrack};
#[cfg(feature = "forms")]
pub use display::{EditorCommand, ReplacementSelection, TextReplacement};
#[cfg(all(windows, feature = "own-pictures"))]
pub use exact_fs::copy_screenshot;
/// An off-thread interpreter for packaged TypeScript functions.
#[cfg(feature = "script")]
pub type Script<S = ()> = display::worker::Worker<false, S>;
#[cfg(feature = "app-code-direct")]
pub use display::app_code::ScriptWithAppCode;
#[cfg(feature = "app-code")]
pub use display::app_code::{self, AppCode};
#[cfg(feature = "app-code")]
pub use display::app_code_services;
#[cfg(feature = "script-http")]
pub use display::{app_files::AppFiles, worker::Requests};
use exact_core_plan::{
    app_source_names, native_tables::NativeTables, vocab::NodeType, Admitted, IntoPlan, Links,
    StyleColumn,
};
#[cfg(all(windows, feature = "screen-capture"))]
pub use exact_pkg_screen_capture as screen_capture;
use exact_plan::Plan;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::{collections::HashMap, time::Duration};

#[cfg(feature = "artwork")]
mod artwork;
#[cfg(all(windows, feature = "file-picker"))]
#[path = "win32/choose.rs"]
mod choose;
#[cfg(all(windows, feature = "clipboard-write"))]
pub mod clipboard;
#[cfg(all(windows, feature = "clipboard-read-image"))]
use clipboard::data as clipboard_data;
#[cfg(all(test, not(windows)))]
mod clipboard_data;
#[cfg(all(feature = "clipboard-read-image", any(windows, test)))]
mod paste;
#[cfg(feature = "artwork")]
pub use artwork::Artwork;
#[cfg(feature = "fields")]
pub mod field;
#[cfg(feature = "forms")]
mod fonts;
#[cfg(feature = "forms")]
pub use fonts::Fonts;
#[cfg(feature = "drops")]
pub mod drops;
#[cfg(feature = "controls")]
pub mod files;
#[cfg(feature = "forms")]
pub mod forms;
#[cfg(feature = "web")]
pub mod frames;
#[cfg(feature = "hints")]
pub mod hints;
#[cfg(all(feature = "controls", any(windows, test)))]
mod options;
#[cfg(feature = "picture-preview")]
mod picture;
#[cfg(feature = "picture-preview")]
pub use picture::PicturePreview;
#[cfg(feature = "web-pictures")]
pub use picture::{Codec, Decode};
#[cfg(feature = "player")]
mod playlist;
#[cfg(feature = "player")]
pub use playlist::PlaylistNames;
#[cfg(feature = "dialog-blur")]
mod backdrop;
#[cfg(any(feature = "taskbar-badge", feature = "reminders"))]
pub mod badge;
#[cfg(feature = "canvas-capture")]
mod canvas_capture;
#[cfg(any(test, all(windows, feature = "taskbar-badge")))]
mod overlay;
#[cfg(feature = "reminders")]
pub mod reminders;
#[cfg(feature = "modules")]
pub mod shape;
#[cfg(feature = "surfaces")]
mod surfaces;
#[cfg(feature = "canvas-capture")]
pub use canvas_capture::CanvasRead;
#[cfg(feature = "app-windows")]
pub mod app_windows;
#[cfg(all(feature = "appearance", any(windows, test)))]
mod colours;
#[cfg(all(feature = "system-theme", any(windows, test)))]
mod newest;
#[cfg(feature = "pull-refresh")]
pub mod pull;
mod turns;
#[cfg(feature = "drops")]
use turns::pointer_positions;
pub use turns::{dispatch, dispatch_composed, dispatch_layers, dispatch_reusing};
use turns::{dispatch_frame, position};
#[cfg(all(feature = "titlebar", any(windows, test)))]
mod caption;
#[cfg(any(
    all(windows, feature = "custom-sidebar"),
    all(test, feature = "titlebar")
))]
mod divider;
#[cfg(all(windows, feature = "titlebar"))]
pub mod titlebar;
#[cfg(windows)]
mod win32;
#[cfg(all(windows, feature = "new-document"))]
pub use choose::choose_file_or_new;
#[cfg(all(windows, feature = "file-picker"))]
pub use choose::{choose, choose_file, sort_file_names};

/// A new document has no path or permission to open the selected file.
#[cfg(feature = "new-document")]
pub enum DocumentChoice {
    Open(std::path::PathBuf),
    New,
    Cancel,
}

#[cfg(feature = "new-document")]
impl From<std::path::PathBuf> for DocumentChoice {
    fn from(path: std::path::PathBuf) -> Self {
        Self::Open(path)
    }
}

#[cfg(all(windows, feature = "place"))]
pub use win32::place as system_place;
#[cfg(all(windows, feature = "resident"))]
pub use win32::resident::raise;
#[cfg(all(windows, feature = "shell"))]
pub use win32::shell::{alert, Shell, Window, WindowKind};
#[cfg(windows)]
pub use win32::*;

#[cfg(all(windows, feature = "directwrite"))]
mod labels;
#[cfg(all(windows, feature = "uniform"))]
mod uniform;
#[cfg(all(test, not(windows), feature = "uniform", feature = "provider-images"))]
#[path = "uniform/files.rs"]
mod uniform_files;
#[cfg(all(windows, feature = "directwrite", feature = "quads"))]
pub use labels::hardware::DeviceText;
#[cfg(all(windows, feature = "directwrite"))]
pub use labels::{Face as LabelFace, Labels, Measurer as LabelMeasurer, Style as LabelStyle};
#[cfg(feature = "button-access")]
pub mod buttons;
#[cfg(feature = "loopback")]
mod loopback;
#[cfg(feature = "local-form")]
pub use loopback::LocalForm;
#[cfg(feature = "loopback")]
pub use loopback::LocalGet;
#[cfg(feature = "tray")]
pub mod popover;
mod preview;
#[cfg(feature = "semantics")]
pub mod tree;
#[cfg(feature = "fields")]
pub use preview::Preview;
#[cfg(feature = "motion")]
mod motion;
#[cfg(feature = "own-pictures")]
mod own_pictures;
mod reads;
#[cfg(all(feature = "sounds", any(windows, test)))]
mod sound;
mod sources;
pub use reads::Host;
#[cfg(feature = "sounds")]
pub use sources::SoundFiles;
pub use sources::Sources;
#[cfg(feature = "surfaces")]
pub use sources::SurfaceLibrary;
#[cfg(all(feature = "authored-tests", any(windows, test)))]
mod authored;
#[cfg(feature = "web-pictures")]
mod detail;
#[cfg(all(test, feature = "web-pictures"))]
mod tests;
mod viewport;
#[cfg(feature = "forms")]
pub use viewport::key_code;
#[cfg(feature = "web-pictures")]
mod web_pictures;
#[path = "win32/wheel.rs"]
mod wheel;
use display::paint::Effects;

/// The declared streams that a window reads.
#[cfg(feature = "event-streams")]
pub type Streams = display::event_streams::Declared;

/// `rows` as `CoreEngine::declare_event_streams` reads them.
#[cfg(feature = "event-streams")]
pub fn streams(rows: &str) -> Streams {
    Streams {
        rows: rows.into(),
        interrupt,
    }
}

/// End the call in which a thread waits for a server. Socket shutdown can leave a synchronous
/// receive waiting for the peer.
#[cfg(any(feature = "event-streams", feature = "local-stream"))]
fn interrupt(_thread: &std::thread::JoinHandle<()>) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: the handle is open for as long as the borrow.
        unsafe {
            windows_sys::Win32::System::IO::CancelSynchronousIo(_thread.as_raw_handle());
        }
    }
}

type Sample<C> = dyn FnMut(&Host<C>, Duration, &mut HashMap<u32, Effect>) -> Result<Option<Duration>, String>
    + Send
    + std::panic::UnwindSafe;

/// A window samples its animation on the engine thread. The next deadline
/// and displayed commands change together after successful presentation.
pub struct Animation<C: Sources = ()> {
    sample: Option<Box<Sample<C>>>,
    next: Option<Duration>,
    projected: Option<u64>,
    effects: HashMap<u32, Effect>,
    pending: Vec<Quad>,
}

impl<C: Sources> Animation<C> {
    /// Each sample receives the live scene and elapsed window time. Use current
    /// node ids only. Return the next absolute sample time or None to sleep
    /// until the scene changes. Late samples skip directly to the current time.
    pub fn new(
        sample: impl FnMut(&Host<C>, Duration, &mut HashMap<u32, Effect>) -> Result<Option<Duration>, String>
            + Send
            + std::panic::UnwindSafe
            + 'static,
    ) -> Self {
        Self {
            sample: Some(Box::new(sample)),
            next: Some(Duration::ZERO),
            projected: None,
            effects: HashMap::new(),
            pending: Vec::new(),
        }
    }

    /// Use the engine clock and its committed offsets for passive keyed leaves.
    pub fn from_contract(host: &mut Host<C>) -> Option<Self> {
        host.project_positions()?;
        Some(Self {
            sample: None,
            next: Some(Duration::ZERO),
            projected: Some(0),
            effects: HashMap::new(),
            pending: Vec::new(),
        })
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.next
    }

    pub fn dispatch(
        &mut self,
        host: &mut Host<C>,
        input: Input,
        now: Duration,
        spare: &mut Vec<u32>,
        batch: &mut Vec<Quad>,
        mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        dispatch_frame::<false, false, _>(
            host,
            input,
            spare,
            Some(batch),
            Some((self, now)),
            None,
            |frame, q, _, _| show(frame, q),
        )
    }
}

mod links;
use links::*;
#[cfg(any(feature = "controls", feature = "script-file", feature = "player"))]
mod selection;
#[cfg(any(feature = "controls", feature = "script-file", feature = "player"))]
pub use selection::*;

#[cfg(all(windows, feature = "player"))]
#[path = "win32/stream.rs"]
mod stream;
#[cfg(all(windows, feature = "player"))]
pub use stream::LocalTrack;

#[cfg(any(feature = "loopback", feature = "global-shortcuts"))]
fn require_grant(manifest: &serde_json::Value, grant: &str) -> Result<(), String> {
    let grants = manifest["grants"].as_array();
    if !grants.is_some_and(|grants| grants.iter().any(|g| g == grant)) {
        return Err(format!("add {grant} to app.json"));
    }
    Ok(())
}

/// Only checked plans can reach CreateWindowExW.
#[cfg_attr(feature = "app-windows", derive(Clone))]
pub struct Program {
    app: Arc<ExactApp>,
    needs_wake: bool,
    #[cfg(feature = "storage")]
    kept_ready: std::sync::OnceLock<()>,
    admitted: Admitted<true, { u32::MAX }>,
    #[cfg(all(windows, feature = "before-unload"))]
    guarded: bool,
    #[cfg(feature = "local-stream")]
    stream: Option<display::PostStream>,
    #[cfg(windows)]
    caption: bool,
    /// Whether each icon's menu ends with a row that ends the app, in a plan that has one.
    #[cfg(all(windows, feature = "tray"))]
    tray: Option<bool>,
    #[cfg(all(windows, feature = "tray"))]
    bar: Option<win32::bar::Menus>,
    next: Arc<AtomicU64>,
    url: String,
    /// Another window of the app opened this one.
    #[cfg(feature = "app-windows")]
    later: bool,
    #[cfg(all(windows, feature = "directwrite"))]
    directwrite: bool,
}

impl Program {
    #[cfg(any(windows, all(test, feature = "web-pictures")))]
    fn notifier<T: Clone>(&self, tx: &T, platform_events: bool) -> Option<Arc<T>> {
        (platform_events || self.needs_wake).then(|| Arc::new(tx.clone()))
    }

    #[cfg(feature = "storage")]
    fn prepare_kept<C: Sources>(&self, calls: &C) {
        if self.app.plan().has_kept_mutations() {
            self.kept_ready.get_or_init(|| match calls.kept_folder() {
                Ok(folder) => self.app.set_kept_folder(folder),
                Err(error) => {
                    eprintln!("Kept operations storage: {error}");
                    self.app
                        .set_kept_store(Box::new(exact_kept_store::Unavailable));
                }
            });
        }
    }

    pub fn decode(bytes: &[u8], url: &str) -> Result<Self, String> {
        Self::admit(preview::decode(bytes)?, url)
    }

    /// Compare native paragraph layout with the default bitmap preview.
    #[cfg(all(windows, feature = "directwrite"))]
    pub fn with_directwrite(mut self) -> Self {
        self.directwrite = true;
        self
    }

    /// The same app, for one of its windows. The first one alone has its tray icons.
    #[cfg(feature = "app-windows")]
    pub fn window(&self, seat: &app_windows::Seat) -> Self {
        let mut program = self.clone();
        program.url = seat.url().into();
        program.later = !seat.first();
        #[cfg(all(windows, feature = "tray"))]
        if program.later {
            program.tray = None;
        }
        program
    }

    pub fn app(&self) -> &Arc<ExactApp> {
        &self.app
    }

    pub fn admit(plan: Plan, url: &str) -> Result<Self, String> {
        Self::checked(plan, url, &())
    }

    /// Check a plan against the provider its window will use.
    #[cfg(feature = "shell")]
    pub fn admit_with<C: Sources>(plan: Plan, url: &str, calls: &C) -> Result<Self, String> {
        Self::checked(plan, url, calls)
    }

    fn checked<C: Sources>(plan: Plan, url: &str, _calls: &C) -> Result<Self, String> {
        #[cfg(feature = "paired-arrows")]
        wheel::check_arrows::<C>(&plan)?;
        let pictures = reads::pictures(&plan, _calls);
        #[cfg(feature = "artwork")]
        if let Some(artwork) = _calls.artwork() {
            artwork.covers(&plan)?;
        }
        #[cfg(feature = "sounds")]
        for name in exact_sounds::files(&plan) {
            if !_calls
                .sounds()
                .is_some_and(|files| files.contains_key(&name))
            {
                return Err(format!("The app's package has no sound `{name}`."));
            }
        }
        let offline = reads::offline(&plan, _calls);
        #[cfg(feature = "post-attention")]
        if C::POST_ATTENTION.is_some() && (offline || _calls.local_post().is_none()) {
            return Err("post attention requires a packaged POST".into());
        }
        if !offline {
            match reads::local(_calls) {
                #[cfg(feature = "loopback")]
                Some(local) => local.admit(&plan, _calls.local_post())?,
                #[cfg(feature = "storage")]
                _ if _calls.answers_http(&plan) => (),
                _ => reads::admit(&plan)?,
            }
        }
        let needs_wake = (cfg!(feature = "surfaces") && !plan.surfaces.is_empty())
            || C::DATA
            || !C::NAMES.is_empty()
            || !offline;
        let mut links = Links {
            native: Some(&const { window_tables::<C>(*LINKS.native.unwrap()) }),
            ..LINKS
        };
        if needs_wake {
            #[cfg(any(feature = "artwork", feature = "surfaces"))]
            let window = {
                const DESKTOP: Links = exact_core_link::dynamic_desktop(StyleColumn::Neutral);
                Links {
                    native: Some(&const { window_tables::<C>(*DESKTOP.native.unwrap()) }),
                    #[cfg(feature = "pointers")]
                    columns: Some(&const { cursor_columns(DESKTOP) }),
                    ..DESKTOP
                }
            };
            #[cfg(not(any(feature = "artwork", feature = "surfaces")))]
            let window = Links {
                native: links.native,
                #[cfg(feature = "pointers")]
                columns: links.columns,
                ..match pictures {
                    true => exact_core_link::dynamic_images(StyleColumn::Neutral),
                    false => exact_core_link::dynamic(StyleColumn::Neutral),
                }
            };
            links = exact_core_link::split_readers(window, false);
        } else if plan.mutations.is_empty()
            && matches!(&*plan.sources, [s] if plan.split_source(s.name)
                && plan.resources.iter().all(|r| r.source == s.name))
        {
            links.data = Some(&const { exact_core_plan::READS.with_split_reads() });
        }
        #[cfg(any(feature = "copy-text", feature = "global-shortcuts"))]
        let output_manifest = _calls.output_manifest();
        #[cfg(feature = "global-shortcuts")]
        buttons::check_shortcut::<C>(&plan, output_manifest)?;
        #[cfg(feature = "copy-text")]
        let writer = match output_manifest {
            Some(json) if exact_core_plan::clipboard_writer_required(&plan) => {
                let manifest = serde_json::from_str(json).map_err(|e| format!("app.json: {e}"))?;
                exact_core_link::clipboard_writer(&plan, &manifest)?
            }
            _ => false,
        };
        #[cfg(not(feature = "copy-text"))]
        let writer = false;
        #[cfg(feature = "motion")]
        {
            links.styles = exact_linux_api::desktop_links().styles;
        }
        let links = links.with_clipboard_writer(writer);
        #[cfg(feature = "surfaces")]
        let links = links.with_surface_errors(!plan.surfaces.is_empty());
        #[cfg(feature = "before-unload")]
        let guarded = exact_core_plan::native_tables::root_before_unload(&plan)
            .map_err(|e| format!("Windows {e}"))?;
        #[cfg(all(not(feature = "before-unload"), feature = "range-text"))]
        let guarded = false;
        #[cfg(feature = "range-text")]
        let range =
            C::INPUTS != 0 && exact_core_plan::any_command(&plan, |name, _| name == "setRangeText");
        #[cfg(all(not(feature = "range-text"), feature = "before-unload"))]
        let range = false;
        #[cfg(any(feature = "range-text", feature = "before-unload"))]
        let links = if guarded || range {
            Links {
                native: Some(&const { display_tables::<C>() }),
                ..links
            }
        } else {
            links
        };
        #[cfg(feature = "player")]
        let mut audio = _calls.media().is_some();
        #[cfg(feature = "player")]
        let mut video = C::VIDEO && audio;
        #[cfg(feature = "text-export")]
        let links = if C::TEXT_EXPORT
            && exact_core_plan::any_command(&plan, |name, n| name == "saveFile" && n == 4)
        {
            let manifest: serde_json::Value = serde_json::from_str(output_manifest.unwrap_or("{}"))
                .map_err(|e| format!("app.json: {e}"))?;
            if !manifest["grants"]
                .as_array()
                .is_some_and(|grants| grants.iter().any(|g| g == "fs.write doc:/"))
            {
                return Err(
                    "saveFile with text requires the fs.write doc:/ grant in app.json".into(),
                );
            }
            Links {
                native: Some(&const { display_tables::<C>().with_text_export() }),
                ..links
            }
        } else {
            links
        };
        #[cfg(feature = "player")]
        let links = if audio {
            Links {
                native: Some(if video {
                    &const {
                        let tables = NativeTables::DESKTOP_VIDEO;
                        #[cfg(feature = "artwork")]
                        let tables = if C::DATA {
                            *exact_core_link::dynamic_desktop(StyleColumn::Neutral)
                                .native
                                .unwrap()
                        } else {
                            tables
                        };
                        media_tables::<C>(tables.with_video_parts())
                    }
                } else {
                    &const { media_tables::<C>(NativeTables::DESKTOP_AUDIO) }
                }),
                ..links
            }
        } else {
            links
        };
        // The checks below read a sound plan, and name an unsupported construct for Windows.
        let plan = plan.into_plan();
        let links = links.with_windows_events();
        let admitted = Host::<C>::admit(plan.clone(), links);
        if admitted.is_err() {
            links.admit(&plan)?;
        }
        #[cfg(feature = "fields")]
        if C::INPUTS != 0 {
            field::admit::inputs(&plan, C::INPUTS, C::FIND_KEYS)?;
        }
        if !cfg!(feature = "shell") && exact_core_plan::lists::uses_strip(&plan) {
            return Err("This display does not scroll sideways. Build exact-windows with --features shell, or omit virtualized=true from the list with display=\"flex\".".into());
        }
        if !cfg!(feature = "shell") && exact_core_plan::lists::has_scroll_from_end(&plan) {
            return Err("This display does not scroll sideways. Build exact-windows with --features shell, or remove scroll-start from the scroll.".into());
        }
        if !cfg!(feature = "shell") && exact_core_plan::snap_changes(&plan) {
            return Err("This display does not rest on elements. Build exact-windows with --features shell, or remove scrollsnapchange from the scroll.".into());
        }
        let mut caption = false;
        for node in plan.nodes.iter() {
            use NodeType::*;
            match NodeType::from_wire(node.node_type) {
                #[cfg(feature = "follow-end")]
                Some(ScrollView) => {
                    exact_core_plan::lists::plain_follow_end(&plan, &node)?;
                }
                #[cfg(not(feature = "follow-end"))]
                Some(ScrollView) => (),
                #[cfg(not(feature = "slider"))]
                Some(Control) if exact_core_plan::range_input(&plan, &node) => {
                    return Err("Enable the slider feature for input type=range on Windows".into());
                }
                #[cfg(not(feature = "controls"))]
                Some(Control) if exact_core_plan::file_input(&plan, &node) => {
                    return Err("Enable the controls feature for input type=file on Windows".into());
                }
                Some(TextInput) if exact_core_plan::color_input(&plan, &node) => {
                    #[cfg(not(feature = "controls"))]
                    return Err(
                        "Enable the controls feature for input type=color on Windows".into(),
                    );
                }
                Some(View | Text | List | Pressable | Control) => (),
                #[cfg(feature = "surfaces")]
                Some(Canvas) if node.surface.is_some() => (),
                Some(Image) if pictures => (),
                #[cfg(feature = "artwork")]
                Some(kind) if pictures && (kind == Svg || kind.is_svg_element()) => (),
                Some(Image) => return Err(reads::no_pictures(&plan)),
                Some(Head) => {
                    if caption || !exact_core_plan::permanent_title(&plan, &node) {
                        return Err(
                            "put one permanent head with only a title under the root view".into(),
                        );
                    }
                    caption = true;
                }
                #[cfg(feature = "player")]
                Some(Video) if audio && exact_core_plan::native_tables::is_audio(&plan, &node) => {
                    audio = false;
                }
                #[cfg(feature = "player")]
                Some(Video) if video && !exact_core_plan::native_tables::is_audio(&plan, &node) => {
                    video = C::DATA && cfg!(feature = "video-feed");
                }
                #[cfg(feature = "fields")]
                Some(TextInput) if C::INPUTS != 0 => (),
                #[cfg(feature = "forms")]
                Some(TextInput) if C::FORMS => (),
                #[cfg(feature = "web")]
                Some(WebView) if _calls.web().is_some() => (),
                Some(TextInput) => return Err(
                    "This display has no text field. Build exact-windows with --features fields."
                        .into(),
                ),
                Some(kind) => return Err(format!("Windows preview cannot display {kind:?}")),
                None => return Err("unknown node type".into()),
            }
        }
        if let Some(name) = app_source_names(&plan).find(|name| !_calls.answers(name)) {
            return Err(format!("Missing Windows application function `{name}`"));
        }
        #[cfg(feature = "drops")]
        let transfers = !(C::DROPS && viewport::only_drops(&plan));
        #[cfg(not(feature = "drops"))]
        let transfers = true;
        if transfers && exact_core_plan::native_tables::plan_uses_transfers(&plan) {
            #[cfg(feature = "text-drag")]
            viewport::admit_drag::<C>(&plan, writer)?;
            #[cfg(not(feature = "text-drag"))]
            return Err("Windows preview does not support Contract drag and drop".into());
        }
        #[cfg(feature = "modules")]
        let linked = _calls.modules();
        #[cfg(not(feature = "modules"))]
        let linked = false;
        if !linked
            && plan
                .modules
                .iter()
                .any(|row| !exact_core_plan::clipboard_module(&plan, &row))
        {
            return Err("Windows preview cannot load native modules".into());
        }
        let mut command = None;
        exact_core_plan::any_command(&plan, |name, arity| match (name, arity) {
            ("focus" | "haptic" | "setLocale", 1)
            | ("setMode", 2)
            | ("preventDefault" | "stopPropagation", 0)
            | ("scrollIntoView", 4)
            | ("scrollBy", 2 | 3) => false,
            #[cfg(feature = "before-unload")]
            ("close", 0) => false,
            #[cfg(feature = "resident")]
            ("close" | "focus" | "hideWindow" | "requestFullscreen" | "exitFullscreen", 0) => false,
            #[cfg(feature = "app-windows")]
            ("openWindow", 1 | 2) => false,
            #[cfg(feature = "shell")]
            ("showModal" | "close", 1) => false,
            #[cfg(feature = "tray")]
            ("showPopover", 2..=4) | ("togglePopover", 2 | 3) | ("hidePopover", 1) => false,
            ("scrollIntoView", 7) if cfg!(feature = "list-seek") => false,
            #[cfg(feature = "range-text")]
            ("setRangeText", 2 | 4 | 5) if C::INPUTS != 0 => false,
            #[cfg(feature = "forms")]
            ("setSelectionRange", 3 | 4) | ("setRangeText", 2 | 4 | 5) if C::FORMS => false,
            #[cfg(all(feature = "forms", feature = "field-markdown"))]
            ("format", 2 | 3) if C::FORMS => false,
            (name, 1) if writer && exact_core_plan::clipboard_command(&plan, name) => false,
            #[cfg(feature = "outside")]
            ("showFile", 2) if C::OUTSIDE && C::FILE_VIEWER => false,
            #[cfg(feature = "share")]
            // Admission refuses a `preview=`, the sixth argument, that this window could reach.
            ("share", 4..=6) if C::OUTSIDE => false,
            #[cfg(feature = "outside")]
            ("openURL" | "setScheme", 1) | ("blur", 0 | 1) if C::OUTSIDE => false,
            #[cfg(feature = "player")]
            ("fastSeek", 2) if C::MEDIA_SEEK && C::MEDIA_TIME => false,
            #[cfg(feature = "text-export")]
            ("saveFile", 4) if C::TEXT_EXPORT => false,
            #[cfg(feature = "web")]
            ("postMessage", 3) | ("navigate" | "traverseHistory", 2) | ("stopLoading", 1) => false,
            #[cfg(feature = "surfaces")]
            ("postMessage", 2) if !plan.surfaces.is_empty() => false,
            #[cfg(feature = "controls")]
            ("showPicker", 1) => false,
            #[cfg(feature = "canvas-capture")]
            ("captureScreenshot", 3) if !plan.surfaces.is_empty() => false,
            // With no player every change already takes effect at once.
            ("motion", 1) => false,
            #[cfg(feature = "motion")]
            (name, 1) if name.starts_with(exact_plan::MOTION_THEN) => false,
            #[cfg(feature = "sounds")]
            (name, _) if exact_plan::SOUND_COMMANDS.contains(&name) => false,
            // It does nothing in an app without an `iframe`.
            ("reload", 2) => false,
            _ => {
                command = Some(name.to_owned());
                true
            }
        });
        if let Some(command) = command {
            return Err(format!(
                "Windows preview cannot execute the host command {command}"
            ));
        }
        let targets = |node: &exact_plan::NodesRow| {
            use exact_core_plan::{node_bindings, vocab::PropId, BindingKey};
            node_bindings(&plan, node).any(|b| b.is_prop(PropId::Target))
        };
        let opens = |node: &exact_plan::NodesRow| {
            #[cfg(feature = "app-windows")]
            use exact_core_plan::opens_apart as opens;
            #[cfg(not(feature = "app-windows"))]
            use exact_core_plan::opens_browser as opens;
            opens(&plan, node, &["https://", "http://"])
        };
        if (plan.nodes.iter()).any(|n| targets(&n) && !opens(&n)) {
            return Err("Windows preview opens only web addresses with a link target".into());
        }
        let admitted = admitted?;
        #[cfg(all(windows, feature = "tray"))]
        let (tray, bar) = (win32::tray::exits(&plan), win32::bar::menus(&plan));
        let app = ExactApp::new(plan);
        #[cfg(feature = "local-stream")]
        let stream = match _calls.local_get() {
            Some(local) => display::PostStream::from_manifest(app.plan(), &local.manifest)?,
            None => None,
        };
        Ok(Self {
            app,
            needs_wake,
            #[cfg(feature = "storage")]
            kept_ready: std::sync::OnceLock::new(),
            admitted,
            #[cfg(all(windows, feature = "before-unload"))]
            guarded,
            #[cfg(feature = "local-stream")]
            stream,
            #[cfg(windows)]
            caption,
            #[cfg(all(windows, feature = "tray"))]
            tray,
            #[cfg(all(windows, feature = "tray"))]
            bar,
            next: Arc::new(AtomicU64::new(1)),
            url: url.into(),
            #[cfg(feature = "app-windows")]
            later: false,
            #[cfg(all(windows, feature = "directwrite"))]
            directwrite: false,
        })
    }
}

/// Client coordinates are physical pixels. Wheel travel is in layout pixels.
#[derive(Clone, Copy)]
pub enum Input {
    #[cfg(feature = "dialog-blur")]
    EffectsChanged,
    Size(u32, u32),
    /// A physical extent and DPI for a window with a persistent viewport.
    Resize((u32, u32), u32),
    Down(i32, i32),
    #[cfg(feature = "slider")]
    Drag(i32),
    /// The pointer moved over the window, or during a press beyond it.
    #[cfg(feature = "shell")]
    Move(i32, i32),
    #[cfg(feature = "shell")]
    Leave,
    /// Sideways travel in layout pixels, right when positive.
    #[cfg(feature = "shell")]
    Pan(i32, i32, f32),
    Up(i32, i32),
    /// Primary press with the modifiers from the window message.
    #[cfg(feature = "pointers")]
    MouseDown(i32, i32, Held),
    /// A primary press in the field that has the focus, whose editor acts on it.
    #[cfg(feature = "pointers")]
    FieldDown(i32, i32, Held),
    /// A move with the modifiers and the primary button.
    #[cfg(feature = "pointers")]
    MouseMove(i32, i32, Held, Button),
    /// A primary release over a page that moved since the message, which presses nothing.
    #[cfg(feature = "pointers")]
    Lift(i32, i32, Held),
    /// Primary release with the modifiers from the window message.
    MouseUp(i32, i32, Held),
    /// A click of the middle button: where it went down and where it came up.
    #[cfg(feature = "app-windows")]
    Middle((i32, i32), (i32, i32)),
    /// Secondary press at a client point, or on the focused control, with the keys held and what
    /// made it.
    Context(Option<(i32, i32)>, Held, PointerType),
    Cancel,
    #[cfg(all(feature = "pointers", feature = "copy-text"))]
    ClearSelection,
    Wheel(i32, i32, f32),
    /// Travel as in `Wheel`, from a finger or a touchpad that can pull a page to refresh it.
    #[cfg(feature = "pull-refresh")]
    Pull(i32, i32, f32, Puller),
    Stroke(&'static str, Held, bool),
    #[cfg(feature = "surfaces")]
    Physical(display::surface_worker::Key),
    /// What points from now on and the modifiers with it, in the flags of a surface's point.
    #[cfg(feature = "surfaces")]
    Pointing(u8),
    #[cfg(feature = "surfaces")]
    BlurCanvas,
    /// A key that types a character, outside a field.
    #[cfg(feature = "tray")]
    Typed(char, Held, bool),
    /// A key that the page heard before the focused field, and that the field then left.
    #[cfg(feature = "forms")]
    Left(&'static str, Held, bool),
    /// A key came up: the physical key, and what it is with the modifiers that are still held. A
    /// key without a name there keeps that of its press.
    #[cfg(feature = "forms")]
    Release(u16, Option<display::keymap::Value>, Held),
    /// The window lost the keyboard and does not see its keys come up.
    #[cfg(feature = "forms")]
    KeysLeft,
    #[cfg(feature = "fields")]
    FieldFocus(bool),
    #[cfg(feature = "fields")]
    FieldTab(bool),
    #[cfg(feature = "custom-sidebar")]
    SidebarWidth(u32),
    Expose,
    Tick,
    Close,
}

impl Targets {
    fn for_program<C: Sources>(_program: &Program) -> Self {
        let targets = Self {
            #[cfg(all(windows, feature = "forms"))]
            releases: (_program.app.plan().handlers.iter())
                .any(|h| h.event == exact_plan::EventKind::Keyup),
            #[cfg(all(feature = "app-windows", any(windows, test)))]
            apart: app_windows::uses(_program.app.plan()),
            ..Self::default()
        };
        #[cfg(feature = "drops")]
        if C::DROPS && drops::takes_drops(_program.app.plan()) {
            let mut targets = targets;
            let tree = Arc::get_mut(&mut targets.tree).expect("a new window owns its targets");
            tree.drops = Some(Box::default());
            return targets;
        }
        targets
    }

    #[cfg(any(windows, all(test, feature = "web-pictures")))]
    fn platform_events(&self) -> bool {
        let events = cfg!(feature = "system-theme");
        #[cfg(feature = "drops")]
        let events = events || self.tree.drops.is_some();
        events
    }
}

/// A window gives messages the identity of the targets visible at receipt.
#[derive(Clone, Default)]
pub struct Targets {
    #[cfg(all(windows, feature = "surfaces"))]
    canvas: Arc<std::sync::Mutex<Option<surfaces::composition::Target>>>,
    #[cfg(feature = "semantics")]
    tree: Arc<tree::Slot>,
    #[cfg(feature = "button-access")]
    buttons: buttons::Slot,
    #[cfg(feature = "picker-result")]
    picker: Option<&'static (char, &'static str)>,
    #[cfg(all(windows, feature = "post-attention"))]
    attention: Option<Arc<std::sync::Mutex<win32::attention::Attention>>>,
    #[cfg(all(windows, feature = "player"))]
    playback: Option<Arc<std::sync::Mutex<win32::playback::Status>>>,
    #[cfg(all(windows, feature = "system-theme"))]
    dark: Arc<newest::Newest<bool>>,
    #[cfg(all(windows, feature = "appearance"))]
    look: Arc<win32::appearance::Look>,
    #[cfg(windows)]
    caption: Option<Arc<std::sync::Mutex<Option<Vec<u16>>>>>,
    #[cfg(all(windows, feature = "fields"))]
    field: Arc<std::sync::Mutex<win32::entry::Pending>>,
    #[cfg(all(windows, feature = "forms"))]
    forms: Arc<std::sync::Mutex<win32::forms::Pending>>,
    /// The app has a `keyup` action. The window wakes it for no other release.
    #[cfg(all(windows, feature = "forms"))]
    releases: bool,
    /// The app opens other windows. The window takes a middle press in no other app.
    #[cfg(all(feature = "app-windows", any(windows, test)))]
    apart: bool,
    #[cfg(all(windows, feature = "web"))]
    frames: Arc<std::sync::Mutex<win32::frames::Pending>>,
    #[cfg(feature = "web")]
    reports: frames::Reports,
    #[cfg(feature = "pull-refresh")]
    pulls: pull::Slot,
    version: Arc<AtomicU64>,
    /// Counts the frames of a page that moves.
    #[cfg(feature = "motion")]
    frame: Arc<AtomicU64>,
    #[cfg(all(windows, feature = "shell"))]
    cursor: Arc<std::sync::atomic::AtomicU8>,
    #[cfg(all(windows, feature = "copy-text"))]
    copies: Arc<std::sync::Mutex<win32::copies::Pending>>,
    #[cfg(all(windows, feature = "share"))]
    share: Arc<win32::share::Panel>,
    #[cfg(all(windows, feature = "controls"))]
    options: Arc<std::sync::Mutex<win32::options::Pending>>,
    #[cfg(all(windows, feature = "hints"))]
    hint: Arc<win32::hints::Slot>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    popup: Arc<std::sync::Mutex<win32::shortcut::Pending>>,
    #[cfg(all(windows, feature = "tray"))]
    tray: Arc<win32::tray::Slot>,
    #[cfg(all(windows, feature = "tray"))]
    bar: Arc<win32::bar::Slot>,
    #[cfg(all(windows, feature = "tray"))]
    popover: Arc<win32::popover::Slot>,
}

pub struct Message {
    #[cfg(all(windows, feature = "surfaces"))]
    composition: Option<Box<(Arc<()>, surfaces::composition::Update)>>,
    #[cfg(feature = "semantics")]
    element: Option<tree::Request>,
    #[cfg(all(windows, feature = "text-drag"))]
    lift: Option<Arc<win32::lift::Ticket>>,
    #[cfg(feature = "button-access")]
    button: Option<buttons::Request>,
    input: Input,
    #[cfg(all(windows, feature = "slider"))]
    drag: Option<win32::Drag>,
    #[cfg(all(windows, feature = "shell"))]
    moved: Option<win32::shell::Moved>,
    #[cfg(all(windows, feature = "post-attention"))]
    minimized_at: u64,
    #[cfg(all(windows, feature = "player"))]
    navigation: Option<std::sync::Weak<()>>,
    #[cfg(feature = "fields")]
    field: Option<field::Event>,
    #[cfg(feature = "web")]
    heard: Option<frames::Heard>,
    #[cfg(all(windows, feature = "copy-text"))]
    press: Option<u64>,
    #[cfg(all(windows, feature = "text-export"))]
    save: Option<Box<win32::save::Job>>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    choice: Option<(Arc<display::host::shortcut::Shortcut>, usize)>,
    /// The node and generation that a person picked in a menu of the system.
    #[cfg(all(windows, feature = "tray"))]
    status: Option<(u32, u32)>,
    /// A show press while the menu stays open, or its closure with any row the person picked.
    #[cfg(all(windows, feature = "tray"))]
    popover: Option<win32::popover::Event>,
    #[cfg(all(windows, feature = "authored-tests"))]
    request: Option<win32::observations::Request>,
    /// How fast the pointer was at a release.
    #[cfg(feature = "pointers")]
    speed: [f32; 2],
    /// The physical key of a press, or zero.
    #[cfg(feature = "forms")]
    code: u16,
    window: Targets,
    version: u64,
    #[cfg(feature = "motion")]
    frame: u64,
}

#[cfg(feature = "picker-result")]
mod picker;

struct Viewport {
    #[cfg(feature = "surfaces")]
    surfaces: Box<surfaces::Canvases>,
    #[cfg(feature = "fields")]
    entries: [Option<field::Entry>; field::LIMIT],
    #[cfg(feature = "forms")]
    forms: forms::Forms,
    #[cfg(feature = "web")]
    frames: frames::Frames,
    #[cfg(feature = "hints")]
    hints: hints::Hints,
    targets: Targets,
    /// How often the window was told to install, move or remove an editor.
    #[cfg(all(windows, feature = "authored-tests"))]
    installs: u64,
    text: TextLayer,
    wheel_since: u64,
    /// The first version whose controls are where they are now.
    #[cfg(feature = "shell")]
    placed_since: u64,
    #[cfg(feature = "shell")]
    generations: Vec<u32>,
    sampled: bool,
    /// The page has a transform, so each frame asks for the poses of its boxes.
    #[cfg(feature = "scales")]
    scales: bool,
    #[cfg(feature = "motion")]
    motion: Option<Box<motion::Player>>,
    pending: Vec<Quad>,
    revision: u64,
    pixels: (u32, u32),
    shown: (u32, u32),
    #[cfg(all(windows, feature = "directwrite"))]
    labels: Option<labels::Labels>,
}

#[derive(Default, Clone)]
pub struct TextLayer {
    #[cfg(all(windows, feature = "directwrite"))]
    labels: Option<Arc<[labels::Ink]>>,
}

impl TextLayer {
    pub fn len(&self) -> usize {
        #[cfg(all(windows, feature = "directwrite"))]
        if let Some(labels) = &self.labels {
            return labels.len();
        }
        0
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct Display<C: Sources = ()> {
    pub host: Host<C>,
    view: Viewport,
    spare: Vec<u32>,
    batch: Vec<Quad>,
}

fn layout((w, h): (u32, u32), dpi: u32) -> Result<(u32, u32), String> {
    if dpi == 0 || w == 0 || h == 0 {
        return Err("cannot lay out a window without a client area and DPI".into());
    }
    let logical = |n: u32| ((n as u64 * 96 + dpi as u64 / 2) / dpi as u64).max(1) as u32;
    Ok((logical(w), logical(h)))
}

impl Display {
    pub fn boot(plan: Plan, pixels: (u32, u32), dpi: u32) -> Result<Self, String> {
        Self::open(&Program::admit(plan, "/")?, pixels, dpi, || {})
    }

    pub fn open(
        program: &Program,
        pixels: (u32, u32),
        dpi: u32,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start(program, (), pixels, dpi, Targets::default(), wake)
    }
}

impl<C: Sources> Display<C> {
    /// The videos that have a player.
    #[cfg(feature = "video-feed")]
    pub fn active_videos(&self) -> Vec<u32> {
        self.host
            .presented()
            .map_or_else(Vec::new, |frame| frame.active_videos(self.host.companion()))
    }

    /// How the layout maps to the pixels of the last frame.
    #[cfg(feature = "player")]
    pub fn grid(&self) -> display::frame::Grid {
        display::frame::Grid::new(self.host.size(), self.view.shown)
    }

    /// How many pixels of the last frame the box of `node` covers.
    #[cfg(feature = "player")]
    pub fn box_size(&self, node: u32) -> (u32, u32) {
        let shown = self.view.shown.0 != 0;
        let Some(item) = self.host.snapshot().item(node).filter(|_| shown) else {
            return (0, 0);
        };
        let (x, y) = self.grid().scale();
        let pixels = |length: f32, scale: f32| (length * scale).round() as u32;
        (pixels(item.node.width, x), pixels(item.node.height, y))
    }

    /// Bind a trusted plan to one window's provider. Loose plans never use this path.
    pub fn with_calls(
        plan: Plan,
        calls: C,
        pixels: (u32, u32),
        dpi: u32,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let program = Program::checked(plan, "/", &calls)?;
        let targets = Targets {
            #[cfg(feature = "picker-result")]
            picker: C::PICKER_SHORTCUT,
            ..Targets::for_program::<C>(&program)
        };
        Self::start(&program, calls, pixels, dpi, targets, wake)
    }

    /// Open a program with the painter that it names.
    pub fn start(
        program: &Program,
        calls: C,
        pixels: (u32, u32),
        dpi: u32,
        targets: Targets,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let size = layout(pixels, dpi)?;
        #[cfg(feature = "storage")]
        program.prepare_kept(&calls);
        #[cfg(feature = "web")]
        let frames = frames::Frames::new(calls.web().cloned());
        let id = program.next.fetch_add(1, Ordering::Relaxed);
        #[cfg(all(windows, feature = "directwrite"))]
        let labels = program
            .directwrite
            .then(labels::Labels::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        #[cfg(all(windows, feature = "forms"))]
        let labels = labels.map(|labels| labels.with_fonts(calls.fonts().cloned()));
        // A standalone display has no window thread to watch the settings.
        #[cfg(all(windows, feature = "dialog-blur"))]
        if !targets.look.blur.active() && exact_core_plan::backdrops::has_blur(program.app.plan()) {
            targets.look.blur.update(win32::appearance::read_effects());
        }
        #[cfg(feature = "artwork")]
        let detail = detail::Detail::told(size, pixels);
        #[cfg(all(windows, feature = "uniform"))]
        let labels = labels.map(|mut labels| {
            let artwork = calls.artwork().cloned().unwrap_or_default();
            labels.uniform = Some(uniform::Uniform::new(artwork, detail.files.clone(), dpi));
            labels
        });
        #[cfg(all(windows, feature = "uniform"))]
        let prepare = {
            let fonts = calls.fonts().cloned();
            move |engine: &mut _| uniform::prepare(engine, fonts)
        };
        #[cfg(not(all(windows, feature = "uniform")))]
        let prepare = |_: &mut _| ();
        #[cfg(feature = "app-windows")]
        let prepare = {
            let later = program.later;
            move |engine: &mut _| {
                prepare(engine);
                if later {
                    display::host::siblings::root_alone(engine);
                }
            }
        };
        #[cfg(feature = "share")]
        let prepare = {
            let share = exact_core_plan::share_required(program.app.plan());
            let files = calls.preview_files();
            let files = files.is_some_and(|(_, grants)| !grants.is_empty());
            move |engine: &mut _| {
                prepare(engine);
                if share {
                    display::host::can_share(engine, files);
                }
            }
        };
        // The first requests of the page can depend on the turn of the display, and on the
        // person's wish for less motion.
        #[cfg(all(windows, feature = "appearance"))]
        let prepare = {
            let turn = targets.look.turn();
            #[cfg(feature = "motion")]
            let still = targets.look.stands_still();
            move |engine: &mut _| {
                prepare(engine);
                #[cfg(feature = "motion")]
                display::host::reduced_motion(engine, still);
                if let Some(turn) = turn {
                    display::host::turn(engine, turn);
                }
            }
        };
        #[cfg(all(windows, feature = "directwrite"))]
        let platform = match &labels {
            Some(labels) => labels.platform(),
            None => display::font::platform(program.app.plan())?,
        };
        #[cfg(not(all(windows, feature = "directwrite")))]
        let platform = display::font::platform(program.app.plan())?;
        #[cfg(feature = "scales")]
        let scales = program
            .app
            .plan()
            .bindings
            .iter()
            .any(|b| exact_core_plan::presentation::transform_binding(&b));
        #[cfg(feature = "motion")]
        let motion = motion::Player::of(program.app.plan())?;
        #[cfg(feature = "motion")]
        let scales = scales || motion.is_some();
        #[cfg(feature = "surfaces")]
        let wake = Arc::new(wake);
        #[cfg(feature = "surfaces")]
        let surfaces = Box::new(surfaces::Canvases::new(wake.clone(), &calls));
        #[cfg(feature = "surfaces")]
        let wake = move || wake();
        #[cfg(all(windows, feature = "uniform"))]
        let _fonts = uniform::Opening;
        let host = if !program.needs_wake {
            Host::boot_window_with(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, Default::default()),
                size,
                wake,
                (platform, prepare),
            )?
        } else {
            let wake = Arc::new(wake);
            let notify = Arc::downgrade(&wake);
            #[cfg(feature = "loopback")]
            let local = calls.local_get().is_some();
            let http = reads::open(program.app.plan(), &calls, notify.clone())?;
            #[cfg(feature = "picture-preview")]
            let pictures = reads::provider(
                program.app.plan(),
                &calls,
                &http,
                notify.clone(),
                #[cfg(feature = "artwork")]
                detail,
            )?;
            let mut host = Host::boot_window_with(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, http),
                size,
                move || wake(),
                (platform, prepare),
            )?;
            #[cfg(feature = "picture-preview")]
            if let Some(install) = pictures {
                install(&mut host)?;
            }
            #[cfg(feature = "loopback")]
            if local {
                host.loopback_with(program.app.plan())?;
                #[cfg(feature = "post-attention")]
                if let Some((gate, success)) = C::POST_ATTENTION {
                    host.post_attention(gate, success)?;
                }
                #[cfg(feature = "local-stream")]
                if let Some(stream) = &program.stream {
                    host.stream_with(stream.clone(), interrupt)?;
                }
            }
            host.wake_with(Box::new(move || {
                if let Some(wake) = notify.upgrade() {
                    wake();
                }
            }));
            // An answer can arrive between boot and installing the mailbox wake.
            host.settle()?;
            host
        };
        #[cfg(any(feature = "fields", feature = "follow-end"))]
        let mut host = host;
        #[cfg(all(windows, feature = "tray"))]
        if let Some(labels) = labels.as_ref().filter(|_| host.points_at_text()) {
            host.draws_text(Box::new(labels.measurer()));
        }
        #[cfg(feature = "follow-end")]
        host.scroll_scale(dpi as f32 / 96.);
        Ok(Self {
            view: Viewport {
                #[cfg(feature = "surfaces")]
                surfaces,
                #[cfg(feature = "fields")]
                entries: field::mount(&mut host)?,
                #[cfg(feature = "forms")]
                forms: Default::default(),
                #[cfg(feature = "web")]
                frames,
                #[cfg(feature = "hints")]
                hints: Default::default(),
                targets,
                #[cfg(all(windows, feature = "authored-tests"))]
                installs: 0,
                text: TextLayer::default(),
                wheel_since: 1,
                #[cfg(feature = "shell")]
                placed_since: 1,
                #[cfg(feature = "shell")]
                generations: Vec::new(),
                sampled: false,
                #[cfg(feature = "scales")]
                scales,
                #[cfg(feature = "motion")]
                motion,
                pending: Vec::new(),
                revision: 0,
                pixels,
                shown: pixels,
                #[cfg(all(windows, feature = "directwrite"))]
                labels,
            },
            host,
            spare: Vec::new(),
            batch: Vec::new(),
        })
    }

    /// Tell the page whether its window has the keyboard. The next frame reports what a field
    /// gains or loses with it.
    #[cfg(feature = "forms")]
    pub fn follow_keyboard(&mut self, here: bool) {
        self.view.forms.away = !here;
    }

    /// The editor that the shown frame needs, and the fields that keep a draft.
    #[cfg(feature = "forms")]
    pub fn forms(&self) -> forms::Shown {
        self.view.forms.publish(&self.host, self.view.shown)
    }

    /// Tell the window what to do with the key that it offered, if there is one.
    #[cfg(feature = "forms")]
    pub fn answer_key(&mut self) {
        self.view.forms.answer();
    }

    /// What the app asked of that editor since the last call, in order.
    #[cfg(feature = "forms")]
    pub fn field_commands(&mut self) -> Vec<display::EditorCommand> {
        forms::commands(&mut self.host)
    }

    /// The web views that the shown frame needs.
    #[cfg(feature = "web")]
    pub fn frames(&mut self) -> Arc<[frames::Shown]> {
        self.view.frames.publish(&self.host, self.view.shown)
    }

    /// What the app asked of these web views, by the number of the document.
    #[cfg(feature = "web")]
    pub fn asks(&mut self) -> Vec<(u64, display::host::pages::Ask)> {
        self.view.frames.asks(&mut self.host)
    }

    pub fn targets(&self) -> Targets {
        self.view.targets.clone()
    }

    /// Show the page in a window, by its handle, as the uniform renderer draws it. Whether it does,
    /// and the frames then have nothing to show. `wake` asks the engine for a turn.
    #[cfg(all(windows, feature = "uniform"))]
    pub(crate) fn present_uniform(
        &mut self,
        window: usize,
        wake: impl Fn() + Send + 'static,
    ) -> Result<bool, String> {
        let labels = self.view.labels.as_mut();
        let Some(uniform) = labels.and_then(|labels| labels.uniform.as_mut()) else {
            return Ok(false);
        };
        uniform.present(uniform::Presenter::start(window, wake)?);
        Ok(true)
    }

    fn receive(&mut self, message: Message) -> Result<Option<Input>, String> {
        let input = self.read(message)?;
        #[cfg(feature = "hints")]
        let input = input.map(|input| self.view.hints.heed(input));
        Ok(input)
    }

    fn read(&mut self, message: Message) -> Result<Option<Input>, String> {
        let input = self.view.accept_for::<C>(&message);
        #[cfg(feature = "pointers")]
        if matches!(input, Some(Input::MouseUp(..) | Input::Lift(..))) {
            self.host.pointer_speed(message.speed);
        }
        #[cfg(feature = "forms")]
        self.host.key_code(message.code.into());
        #[cfg(feature = "motion")]
        if let Some(motion) = &mut self.view.motion {
            motion.seen = message.frame;
        }
        #[cfg(feature = "web")]
        let input = {
            let view = &mut self.view;
            let told = view.frames.told(&mut self.host, &view.targets.reports)?;
            input.or(told.then_some(Input::Tick))
        };
        #[cfg(feature = "button-access")]
        if let (Some(_), Some(request)) = (input, message.button) {
            request.deliver(&mut self.host)?;
        }
        #[cfg(feature = "semantics")]
        if let (Some(_), Some(request)) = (input, message.element) {
            self.view.act(&mut self.host, request)?;
        }
        #[cfg(feature = "web")]
        if let (Some(_), Some(heard)) = (input, message.heard) {
            #[cfg(feature = "hints")]
            self.view.hints.heard(&heard);
            let shown = self.view.shown;
            self.view.frames.deliver(&mut self.host, heard, shown)?;
        }
        #[cfg(feature = "forms")]
        if C::FORMS {
            let event = message.field.filter(|_| input.is_some());
            #[cfg(feature = "hints")]
            let event = event.filter(|event| !self.view.hints.closes_with(event));
            let key = event.map(|e| self.view.forms.deliver(&mut self.host, e));
            return Ok(key.transpose()?.flatten().or(input));
        }
        #[cfg(feature = "fields")]
        if let (Some(_), Some(event)) = (input, message.field) {
            self.deliver_field(event, message.version)?;
        }
        Ok(input)
    }

    pub fn deliver(
        &mut self,
        message: Message,
        show: impl FnMut(Frame, (u32, u32)) -> Result<Frame, String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        self.dispatch(input, show)
    }
}

#[cfg(any(feature = "drops", all(feature = "outside", any(windows, test))))]
mod file_name;
#[cfg(all(feature = "share", any(windows, test)))]
mod share;
#[cfg(all(feature = "outside", any(windows, test)))]
mod shown_file;
