//! The videos that a GTK window plays from the app's own files and from the web (LLP 1042).
use super::{images, read_url, App, Plan, PropId, Refusals};
use exact_core_plan::{native_tables::is_audio, AdmissionSite, BindingKey};
use exact_plan::{BindingsRow, EventKind, NodesId, NodesRow};
use exact_schema::NodeType;
use std::{collections::BTreeSet, path::Path};

pub mod rendition;

/// Times in a file are rounded. Half a millisecond keeps the frame before a part, and the one at
/// its end, out of it.
pub const ROUNDING: f64 = 0.0005;

/// The parts of `list`, which has the form `1:5,7:10`, if they are in order and in the file.
pub fn cuts<T>(
    list: &str,
    length: f64,
    mut range: impl FnMut(f64, f64) -> Option<T>,
) -> Option<Vec<T>> {
    let mut last = 0.;
    let cut = |pair: &str| {
        let (start, end) = pair.split_once(':')?;
        let (start, end): (f64, f64) = (start.parse().ok()?, end.parse().ok()?);
        let ordered = start >= last && end.is_finite() && end > start;
        let fits = ordered && start < length && end <= length + ROUNDING;
        last = end;
        if fits {
            range(start, end.min(length))
        } else {
            None
        }
    };
    list.split(',').map(cut).collect()
}

/// Ends the protocol of a presenter that links the video player.
pub const PART: &str = "+video";
pub const REPAIR: &str =
    "This presenter was built without the video player. Install it again with the `videos` Cargo feature.";

const WINDOW: &str = "This Linux window plays no video. An app plays none with a drawing of its own Rust or a game. Leave the video out of the Linux entry.";
const SOURCE: &str = "Linux plays a video from the app's own files or from an https address. Give it a literal `src`, or a choice of literals, such as \"assets/clip.mp4\" or \"https://example.com/clip.m3u8\". A file of the app is an .mp4, .m4v, .mov or .webm.";
const DATA: &str = "Linux plays an address from data only if it is on a server that the `url` of a `fetch` or a `source` writes, and this app writes none. Read the list that has the address with a `resource`, or give the video a literal `src`.";
const START: &str = "Remove `-exact-video-start` from the video. On Linux it chooses the start of an https .m3u8 stream, which this `src` does not name.";
/// What the admission calls a video that asks for the system's controls.
pub const CONTROLS: &str = "value.prop.controls";
pub const CONTROLS_REPAIR: &str = "Linux draws no playback controls. Remove `controls` from the video, or set it to the literal `false`, and put the actions on buttons.";
const CUTS: &str = "Use a local video file with `-exact-video-cuts`. Linux joins the cuts of a file of the app, and not of an address or of data.";
const EVENT: &str = "Put this handler on a `video`.";

fn node(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Video as u8 && !is_audio(plan, node)
}

pub fn used(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| node(plan, &n))
}

/// The files that the videos of the app name, which the build puts beside the app.
pub fn files(plan: &Plan) -> BTreeSet<String> {
    let named = Sources::read(plan).named;
    named.into_iter().filter(|name| !read_url(name)).collect()
}

/// Whether a video can come from a web address.
pub fn remote(plan: &Plan) -> bool {
    let sources = Sources::read(plan);
    !sources.origins.is_empty() || sources.named.iter().any(|name| read_url(name))
}

/// Whether a command moves a video.
#[cfg(any(feature = "activities", feature = "signed-live"))]
pub(super) fn moves(name: &str, args: u64) -> bool {
    (name, args) == ("fastSeek", 2)
}

/// What the videos of an app can play.
#[derive(Default)]
pub struct Sources {
    /// The files and addresses in the plan.
    named: BTreeSet<String>,
    /// The servers that an address from data can be on.
    origins: BTreeSet<String>,
}

impl Sources {
    pub fn read(plan: &Plan) -> Self {
        let mut all = Self::default();
        for row in plan.nodes.iter().filter(|row| node(plan, row)) {
            match sources(plan, &row) {
                Ok(Some(named)) => all.named.extend(named),
                Ok(None) if all.origins.is_empty() => all.origins = images::origins(plan),
                _ => {}
            }
        }
        all
    }

    pub fn permit(&self, source: &str) -> bool {
        self.named.contains(source)
            || read_url(source)
                && images::origin(source).is_some_and(|origin| self.origins.contains(origin))
    }
}

/// The files and addresses that a video can play, or `None` if data names them.
fn sources(plan: &Plan, node: &NodesRow) -> Result<Option<BTreeSet<String>>, &'static str> {
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    let source = bindings.find(|b| b.is_prop(PropId::Src)).ok_or(SOURCE)?;
    let Some(files) = images::sources(plan, node, &source) else {
        return match images::origins(plan).is_empty() {
            true => Err(DATA),
            false => Ok(None),
        };
    };
    let plays = |file: &String| {
        if read_url(file) {
            return true;
        }
        // Cameras write `.MP4` and `.MOV`.
        let kind = file
            .rsplit_once('.')
            .map(|(_, kind)| kind.to_ascii_lowercase());
        file.starts_with("assets/")
            && !file.split('/').any(|part| part == "..")
            && matches!(kind.as_deref(), Some("mp4" | "m4v" | "mov" | "webm"))
    };
    // A picked file has no name before the app runs.
    match !files.is_empty() && files.iter().all(plays) {
        true => Ok(Some(files)),
        false => Err(SOURCE),
    }
}

pub(super) fn admit(app: &App, plan: &Plan) -> Result<(), Refusals> {
    let whole = match window(app) {
        false => Err(WINDOW),
        true if cfg!(not(feature = "videos")) => Err(REPAIR),
        true => Ok(()),
    };
    check(plan, whole)
}

/// Refuses each video whose file is not in the app's folder.
pub fn held(root: &Path, plan: &Plan) -> Result<(), Refusals> {
    let mut refusals = Refusals::default();
    for (index, row) in plan.nodes.iter().enumerate() {
        let named = node(plan, &row).then(|| sources(plan, &row).ok().flatten());
        for file in named.flatten().unwrap_or_default() {
            if !read_url(&file) && !root.join(&file).is_file() {
                let why = format!(
                    "The app has no file `{file}`. Add the file to the app or correct its path."
                );
                refusals.check(AdmissionSite::Node(NodesId(index as u32)), Err(why));
            }
        }
    }
    refusals.finish()
}

/// Why no window plays a video of this plan or sends one of its events.
pub fn refusals(plan: &Plan) -> Refusals {
    check(plan, Ok(())).err().unwrap_or_default()
}

fn check(plan: &Plan, window: Result<(), &str>) -> Result<(), Refusals> {
    let mut refusals = Refusals::default();
    for (index, row) in plan.nodes.iter().enumerate() {
        let id = NodesId(index as u32);
        if node(plan, &row) {
            let plays = window.and_then(|()| {
                let sources = sources(plan, &row)?;
                let bound = |prop| row.bindings.iter().any(|id| plan.binding(id).is_prop(prop));
                let (best, cuts) = (bound(PropId::VideoStart), bound(PropId::VideoCuts));
                let local = |all: &BTreeSet<String>| !all.iter().any(|source| read_url(source));
                if cuts && !sources.as_ref().is_some_and(local) {
                    return Err(CUTS);
                }
                let streams = sources.is_none_or(|all| all.iter().any(|source| stream(source)));
                match best && !streams {
                    true => Err(START),
                    false => Ok(()),
                }
            });
            refusals.check(AdmissionSite::Node(id), plays.map_err(String::from));
            continue;
        }
        if is_audio(plan, &row) {
            continue;
        }
        for handler in row.handlers.iter() {
            use EventKind::{Durationchange, Ended, Pause, Play, Playing, Timeupdate};
            let result = match plan.handler(handler).event {
                Play | Playing | Pause | Ended | Timeupdate | Durationchange => Err(EVENT.into()),
                _ => Ok(()),
            };
            refusals.check(AdmissionSite::Handler(id, handler), result);
        }
    }
    refusals.finish()
}

/// Whether `source` is the address of an HLS playlist.
pub fn stream(source: &str) -> bool {
    let path = source.split('?').next().unwrap_or_default();
    read_url(source) && path.to_ascii_lowercase().ends_with(".m3u8")
}

/// Whether the player of a video reads this binding. The checks of every element have the others.
pub(super) fn takes(plan: &Plan, row: &NodesRow, binding: &BindingsRow) -> bool {
    use PropId::*;
    let read = [
        Src,
        Paused,
        Autoplay,
        Loop,
        Muted,
        Volume,
        CurrentTime,
        StartTime,
        EndTime,
        Playsinline,
        VideoStart,
        VideoCuts,
        Controls,
        Poster,
        PlaybackRate,
    ];
    node(plan, row) && read.iter().any(|&prop| binding.is_prop(prop))
}

/// Whether the window of `app` links players.
pub(super) fn window(app: &App) -> bool {
    use super::Payload;
    let own = match &app.payload {
        None | Some(Payload::Device(_)) => true,
        #[cfg(feature = "drawing-activities")]
        Some(Payload::ActivityQueries(_, receipt)) if receipt.drawing.is_some() => false,
        #[cfg(feature = "facts")]
        Some(Payload::Facts(_)) => true,
        #[cfg(feature = "signed-live")]
        Some(Payload::Live(_)) => true,
        #[cfg(feature = "activities")]
        Some(Payload::Activities(_)) => true,
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(..)) => true,
        #[cfg(feature = "script")]
        Some(Payload::Script(_) | Payload::Documents(..) | Payload::DeviceScript(..)) => true,
        #[cfg(feature = "queries")]
        Some(Payload::Queries(_)) => true,
        #[cfg(feature = "providers")]
        Some(Payload::Providers(_)) => true,
        #[cfg(feature = "account")]
        Some(Payload::Account(_)) => true,
        #[allow(unreachable_patterns, reason = "a build can link none of the others")]
        Some(_) => false,
    };
    own && app.world.is_none()
}
