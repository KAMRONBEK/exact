//! Pay-for-use HTML `<video>` / `<audio>` playback and gallery/route transition support.
//! Emits zero bytes on plans with no `NodeType::Video` nodes (`P9`, `P12`).
use crate::control_emission::{choose, optional, pick};
use crate::events::{Carried, Lowered, Template};
use crate::{
    census::Census,
    control::ColdControls,
    expr::{lower, Scope},
    plan::{first_prop, Plan},
    projection::props,
};
use exact_kernel_style::{NodeType, PropId, PropList};
use exact_module_schema::local::media;
use exact_plan::{BindingKind, BindingsRow, EventKind, NodesId, NodesRow};
use std::collections::BTreeSet;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Media {
    pub(crate) enabled: bool,
    pub(crate) recorded: Recorded,
    picture_events: bool,
    /// A video floats when the viewer leaves the page.
    auto_picture: bool,
    rate_events: bool,
    /// A player names what the system's controls show.
    metadata: bool,
    /// A video plays one part of its file.
    parts: bool,
    jumps: bool,
    /// A video plays a list of cuts.
    cuts: bool,
    /// A player names several files in `source` children.
    listed: bool,
    /// A player can go on in a hidden page.
    background: bool,
    /// `audio_session` lets every `audio` go on in one.
    sounds: bool,
}

impl Media {
    pub(crate) fn init(manifest: &serde_json::Value, plan: &mut Plan, census: &mut Census) {
        let session = manifest["audio_session"].as_str();
        let playback = matches!(session, Some("playback" | "playback-mix"));
        let mut media = Self::default();
        for (site, node) in plan.view_nodes() {
            media.enabled |= node.node_type == NodeType::Video as u8;
            media.metadata |= props::has_prop(plan, site, PropId::MediaTitle);
            if floats(plan, site) {
                if !url_video(plan, site, &node) {
                    census.refuse(format!("node:{site}"), url_video_only(AUTO_PICTURE.name()));
                }
                media.auto_picture = true;
            }
            media.cuts |= props::has_prop(plan, site, PropId::VideoCuts);
            media.parts |= [PropId::StartTime, PropId::EndTime, PropId::VideoCuts]
                .iter()
                .any(|id| props::has_prop(plan, site, *id));
            media.jumps |= jumps(plan, &node);
            let listed = sources(plan, site, &node).next().is_some();
            if listed && props::has_prop(plan, site, PropId::VideoCuts) {
                census.refuse(
                    format!("node:{site}"),
                    "Name one file in `src` for a video with `-exact-video-cuts`.",
                );
            }
            media.listed |= listed;
            media.sounds |=
                playback && props::direct(plan, site, PropId::SemanticTag) == Some("audio");
            media.background |= media.sounds
                || props::has_prop(plan, site, PropId::AudiovisualBackgroundPlaybackPolicy);
            for event in plan.events(&node) {
                media.rate_events |= event == EventKind::Ratechange;
                if picture_event(event) {
                    if !url_video(plan, site, &node) {
                        census.refuse(format!("node:{site}"), url_video_only(event.name()));
                    }
                    media.picture_events = true;
                }
            }
        }
        census.media = media.clone();
        plan.facts.media = media;
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }
}

const AUTO_PICTURE: PropId = PropId::CanStartPictureInPictureAutomaticallyFromInline;

/// Whether a video can float when the viewer leaves the page.
fn floats(plan: &Plan, site: usize) -> bool {
    props::binding(plan, site, AUTO_PICTURE)
        .map(|row| crate::expr::constant(plan, row.expr, &Scope::default()))
        .is_some_and(|value| value.and_then(|v| v.as_bool()) != Some(false))
}

fn picture_event(event: EventKind) -> bool {
    matches!(
        event,
        EventKind::Enterpictureinpicture
            | EventKind::Leavepictureinpicture
            | EventKind::Pictureinpictureerror
    )
}

/// A floating window and a browser that chooses between source children both need
/// the same native element throughout playback. Where one video floats by itself, the
/// browser's own button can choose any video of the page.
pub(crate) fn jumps(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Video as u8
        && first_prop(plan, node, PropId::Src).is_some()
        && [PropId::StartTime, PropId::EndTime].iter().any(|id| {
            first_prop(plan, node, *id)
                .is_some_and(|b| !crate::bindings::settled(plan, b.expr, node.arm))
        })
        && !crate::commands::selected(plan).picture
        && !plan.events(node).any(picture_event)
        && !plan.view_nodes().any(|(site, _)| floats(plan, site))
}

fn url_video_only(name: &str) -> String {
    format!("Use {name} on a video with a URL source and without `-exact-video-cuts`.")
}

pub(crate) fn url_video(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    node.node_type == NodeType::Video as u8
        && (props::has_prop(plan, site, PropId::Src) || sources(plan, site, node).next().is_some())
        && props::direct(plan, site, PropId::SemanticTag) != Some("audio")
        // Its elements take turns, and the floating window would keep the first one.
        && !props::has_prop(plan, site, PropId::VideoCuts)
}

/// The files that a player names in its `source` children.
fn sources<'a>(
    plan: &'a Plan,
    site: usize,
    node: &NodesRow,
) -> impl Iterator<Item = BindingsRow> + 'a {
    (node.node_type == NodeType::Video as u8)
        .then(|| plan.children(Some(NodesId(site as u32)), node.arm).0)
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(|&id| props::direct(plan, id, PropId::SemanticTag) == Some("source"))
        .filter_map(|id| props::binding(plan, id, PropId::Src))
}

pub(crate) fn picture_target(
    plan: &Plan,
    from: Option<usize>,
    argument: &str,
) -> Result<(), String> {
    check_target(
        plan,
        from,
        argument,
        "requestPictureInPicture",
        url_video,
        "requestPictureInPicture needs a URL video. Pass the id of a video with a src and without `-exact-video-cuts`.",
    )
}

pub(crate) fn seek_target(plan: &Plan, from: Option<usize>, argument: &str) -> Result<(), String> {
    check_target(
        plan,
        from,
        argument,
        "fastSeek",
        |_, _, node| node.node_type == NodeType::Video as u8,
        "fastSeek needs a player. Pass the id of a video or audio.",
    )
}

/// Whether an imported operation is `playbackLevel`.
pub(crate) fn is_level(plan: &Plan, row: &exact_plan::ModulesRow) -> bool {
    plan.str(row.declared) == media::PLAYBACK_LEVEL && plan.str(row.package) == media::PACKAGE_ID
}

pub(crate) fn reads_level(plan: &Plan) -> bool {
    plan.modules.iter().any(|row| is_level(plan, row))
}

pub(crate) fn level_target(plan: &Plan, argument: &str) -> Result<(), String> {
    check_target(
        plan,
        None,
        argument,
        "playbackLevel",
        |plan, site, _| props::direct(plan, site, PropId::SemanticTag) == Some("audio"),
        "playbackLevel needs a sound. Pass the id of an audio.",
    )
}

fn check_target(
    plan: &Plan,
    from: Option<usize>,
    argument: &str,
    command: &str,
    takes: impl Fn(&Plan, usize, &NodesRow) -> bool,
    repair: &str,
) -> Result<(), String> {
    let literal = serde_json::from_str::<String>(argument).ok();
    if let Some(id) = &literal {
        crate::focus::validate(plan, from, id, command)?;
    }
    // A computed id can supply an unresolved name, but cannot change a known target.
    let mut computed = false;
    let mut wrong = None;
    for (site, node) in plan.view_nodes() {
        if !props::has_prop(plan, site, PropId::Id) {
            continue;
        }
        let accepts = takes(plan, site, &node);
        match (&literal, props::literal(plan, site, PropId::Id)) {
            (None, _) if accepts => return Ok(()),
            (Some(id), Some(target)) if target == *id && crate::focus::reachable(plan, site) => {
                if accepts {
                    return Ok(());
                }
                wrong = Some((id, node));
            }
            (_, None) => computed |= accepts,
            _ => {}
        }
    }
    if let Some((id, node)) = wrong {
        let (tag, _) = crate::projection::nodes::plan_element(plan, &node).map_err(|_| repair)?;
        return Err(format!("The id `{id}` belongs to `{tag}`. {repair}"));
    }
    if computed {
        Ok(())
    } else {
        Err(repair.into())
    }
}

/// Emit the `,media:{...}` live row field for a `NodeType::Video` (`<video>` / `<audio>`) node
/// so `mediaSync(node, row.media)` synchronizes controlled playback props and route/gallery
/// visibility state on every mount and commit.
pub(crate) fn row_field(plan: &Plan, node: &NodesRow, scope: &Scope) -> Result<String, String> {
    if !plan.facts.media.enabled() || node.node_type != NodeType::Video as u8 {
        return Ok(String::new());
    }
    let mut entries = Vec::new();
    let mut metadata = Vec::new();
    for b in crate::plan::bindings(plan, node) {
        if b.kind != BindingKind::Prop {
            continue;
        }
        let Some(prop) = PropId::from_wire(b.id) else {
            continue;
        };
        let key = match prop {
            PropId::Src => "src",
            PropId::Muted => "muted",
            PropId::Paused => "paused",
            PropId::Volume => "volume",
            PropId::PlaybackRate => "playbackRate",
            PropId::CurrentTime => "currentTime",
            PropId::StartTime => "startTime",
            PropId::EndTime => "endTime",
            PropId::VideoCuts => "cuts",
            PropId::PreservesPitch => "preservesPitch",
            PropId::PlaybackVisibilityThreshold => "playbackVisibilityThreshold",
            PropId::Disablepictureinpicture => "disablepictureinpicture",
            PropId::AllowsPictureInPicturePlayback => "allowsPictureInPicturePlayback",
            AUTO_PICTURE if plan.facts.media.auto_picture => "auto",
            PropId::AudiovisualBackgroundPlaybackPolicy => "policy",
            PropId::MediaTitle => "title",
            PropId::MediaArtist => "artist",
            PropId::MediaAlbum => "album",
            PropId::MediaArtwork => "artwork",
            _ => continue,
        };
        let mut expr = lower(plan, b.expr, scope)?;
        let address = match prop {
            PropId::Src => Some(props::Printer::Media),
            PropId::MediaArtwork => Some(props::Printer::Image),
            _ => None,
        };
        if let Some(address) = address {
            expr = address.live_text(plan, &expr, crate::projection::nodes::HTML)?;
        }
        let list = match prop {
            PropId::MediaTitle
            | PropId::MediaArtist
            | PropId::MediaAlbum
            | PropId::MediaArtwork => &mut metadata,
            _ => &mut entries,
        };
        list.push(format!("{key}:{expr}"));
    }
    if !metadata.is_empty() {
        entries.push(format!("metadata:{{{}}}", metadata.join(",")));
    }
    Ok(format!(",media:{{{}}}", entries.join(",")))
}

/// The media events that a document's own nodes hear, and what their recorder carries for them.
#[derive(Default)]
pub(crate) struct Early {
    pub(crate) kinds: BTreeSet<&'static str>,
    pub(crate) needs: Needs,
    /// A managed frame has an action, whose event only a script in a module can miss.
    frames: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Needs {
    /// A command can undo a later play or pause.
    playback: bool,
    /// Such an element can start without anyone's choice, and the page can stop it.
    autoplay: bool,
    /// A command can undo a later seek.
    times: bool,
    /// An element can take another source.
    pub(crate) sources: bool,
    /// One of the files of a player can change.
    listed: bool,
    pub(crate) recorded: Recorded,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub(crate) struct Recorded {
    time: bool,
    duration: bool,
    error: bool,
}

impl Recorded {
    pub(crate) fn player_event(self, plan: &Plan, mut row: Lowered) -> Lowered {
        row.carried = match row.dom {
            // At a join, the script tells the end of the cut in the event.
            "playing" | "timeupdate" if self.time || plan.facts.media.cuts => {
                Carried::Fixed(&["(v=>Number.isFinite(v)?v:0)((e._media??e.target)?.currentTime)"])
            }
            "durationchange" if self.duration => {
                Carried::Fixed(&["(v=>Number.isFinite(v)?v:0)((e._media??e.target)?.duration)"])
            }
            "error" if self.error => {
                Carried::Fixed(&["e.message??e.mediaError??mediaErrorCode(e._media??e.target)"])
            }
            _ => row.carried,
        };
        row
    }
}

impl Needs {
    /// An element gets commands, which leave what a person chose later. The recorder counts
    /// those choices for the load they are of.
    fn commands(&self) -> bool {
        self.playback || self.times
    }

    fn loads(&self) -> bool {
        self.commands() && self.sources
    }
}

fn seeks(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Video as u8 && crate::commands::selected(plan).media_seek
}

/// The events of an element that the document records. Before a command seeks, it needs to know
/// whether the person did later, also where no action hears that.
fn kinds(plan: &Plan, node: &NodesRow) -> Vec<&'static str> {
    let mut kinds = crate::active::events::media(plan, node);
    kinds.extend(seeks(plan, node).then_some("seeking"));
    kinds
}

impl Early {
    /// A request can add an element whose printed properties are unknown at publication.
    pub(crate) fn hear(
        &mut self,
        plan: &Plan,
        (site, node): (usize, &NodesRow),
        props: Option<&PropList>,
        census: &Census,
    ) {
        let heard = kinds(plan, node);
        // A module of its own fills a managed frame, after an inline script has run.
        let frame = !heard.is_empty() && crate::preview::managed(plan, node);
        self.frames |= frame;
        let silent = heard.is_empty();
        if silent && node.node_type != NodeType::Video as u8
            || frame && (census.own_scripts || !census.data_regions)
        {
            return;
        }
        let changes = |prop| {
            first_prop(plan, node, prop)
                .is_some_and(|row| !crate::bindings::settled(plan, row.expr, node.arm))
        };
        let listed = sources(plan, site, node)
            .any(|row| !crate::bindings::settled(plan, row.expr, node.arm));
        let sources = changes(PropId::Src) || changes(PropId::ImageSource) || listed;
        let paused = first_prop(plan, node, PropId::Paused).is_some();
        let needs = &mut self.needs;
        let possible = |id| {
            props.map_or_else(
                || {
                    first_prop(plan, node, id).is_some_and(|row| {
                        crate::expr::constant(plan, row.expr, &Scope::default())
                            .and_then(|value| value.as_bool())
                            != Some(false)
                    })
                },
                |props| props.bool(id) == Some(true),
            )
        };
        needs.autoplay |=
            possible(PropId::Autoplay) && (possible(PropId::Paused) || changes(PropId::Paused));
        // A metadata or image action can control a player with no actions of its own.
        let times = changes(PropId::CurrentTime) || seeks(plan, node);
        needs.sources |= sources && (!silent || paused || times);
        needs.listed |= needs.sources && listed;
        if node.node_type == NodeType::Video as u8 {
            needs.recorded.time |= heard.contains(&"timeupdate") || heard.contains(&"playing");
            needs.recorded.duration |= heard.contains(&"durationchange");
            needs.recorded.error |= heard.contains(&"error");
        }
        needs.times |= times;
        needs.playback |= paused;
        self.kinds.extend(heard);
    }
}

/// The boot of a data split keeps an event that follows a press it holds.
pub(crate) const HELD: &str = "r._boot?.(send)||";
/// A submit that follows one also waits, and the browser then sends it again.
pub(crate) const HELD_SUBMIT: &str = "r._boot?.(()=>n.form?.requestSubmit())||";

/// Sends the events of a page that logs no press, after the elements have their listeners. The
/// first listener schedules it for all of them.
const SEND: &str = "if(r._media&&!r._media.due){r._media.due=1;queueMicrotask(()=>{const early=r._media;r._media=null;for(const [,send] of early)send();});}";

/// Whether to keep each marked part of a script, whose documents can record media events. The
/// runtime module of a data split sends what no log delivers; an `inline` script does it itself.
pub(crate) fn parts(records: bool, inline: bool, sources: bool) -> [(&'static str, bool); 3] {
    [
        ("media.log", records),
        ("media.send", records && inline),
        ("media.sources", sources),
    ]
}

// Native controls can hide the pointer event. A key sent to another field also
// activates the document, even while the pointer rests over the player.
fn user_start(element: &str) -> String {
    format!("navigator.userActivation?.isActive&&({element}.matches(':focus-within')||document.activeElement===document.body&&{element}.matches(':hover'))")
}

impl ColdControls {
    /// Takes what the script needs for the media events in `early`. In a module, the script has
    /// the parts of every document between marks, so that all documents write the same one.
    pub(crate) fn hear(&mut self, plan: &Plan, early: &mut Early, census: &Census) {
        // An embedding module writes the markup and attaches the actions in one task.
        if census.embed.is_some() {
            *early = Early::default();
        }

        let hears = |node: &NodesRow| !kinds(plan, node).is_empty();
        self.shared = census.data_regions
            && plan.facts.cold_region.is_none()
            && plan.view_nodes().any(|(_, node)| hears(&node));
        // A held press or submit can issue a playback command even when the player has no listeners.
        self.media = !early.kinds.is_empty() || early.needs.playback && (self.press || self.submit);
        self.media_log = self.media || census.shared_log.is_some();
        self.choice_reader |= census.shared_log.unwrap_or_default();
        self.early = pick(self.media, early.needs);
        self.frames = early.frames;
    }

    fn part(self, name: &str, text: &str) -> String {
        if self.shared {
            format!("/*{name}{{*/{text}/*}}{name}*/")
        } else {
            pick(self.media, text).into()
        }
    }

    /// A part of the script that delivers the log.
    pub(crate) fn logged(self, text: &str) -> String {
        self.part("media.log", text)
    }

    /// Finish recording after the listeners attach. A page without an input log also replays here.
    pub(crate) fn sent(self) -> String {
        let mut send = optional(!self.actions(), || self.part("media.send", SEND));
        // Source changes still matter during replay, including the last held press.
        if self.shared || self.early.sources {
            send += &self.part("media.sources", "if(r._sources){const observer=r._sources;r._sources=null;queueMicrotask(()=>observer.disconnect());}");
        }
        send
    }

    /// The listeners that keep the document's media events, in `early`, for the script.
    /// `module` says that the actions come in modules.
    pub(crate) fn recorder(self, early: &Early, module: bool) -> String {
        let (kinds, early) = (&early.kinds, early.needs);
        // An event keeps the values it carried. Where an action can change a source, or
        // change it away and back, it counts while its element keeps the load that sent it.
        let time = kinds.contains("timeupdate") || kinds.contains("playing");
        let read = [
            (time, "currentTime"),
            (kinds.contains("durationchange"), "duration"),
            (kinds.contains("ratechange"), "playbackRate"),
            (kinds.contains("error"), "error"),
        ]
        .into_iter()
        .filter_map(|(kept, value)| kept.then_some(value));
        let values = crate::resource::comma(read);
        let (read, values) = if values.is_empty() {
            Default::default()
        } else {
            (
                format!(",{{{values}}}=n"),
                format!("e._media={{{values}}};"),
            )
        };
        // A command from before a choice that a person made would undo it, so the choices that
        // wait in the log are counted. A first `play` can come from `autoplay`, unless a person
        // just used the player after the browser blocked the automatic start.
        // Before the script, `_early` tells whether the element stopped. While an event is sent,
        // it is what that event tells.
        let mut types = kinds.clone();
        let (mut choice, mut chosen) = Default::default();
        if early.commands() {
            let manual = optional(early.autoplay, || {
                format!("&&(!n.autoplay||n._early!==undefined||{})", user_start("n"))
            });
            let plays = format!("halted||type==='play'{manual}?'plays':");
            types.extend(["pause", "play"].into_iter().filter(|_| early.playback));
            types.extend(early.times.then_some("seeking"));
            choice = format!(
                "{}const choice={}{}0;if(choice)load[choice]=(load[choice]|0)+1;{}",
                pick(
                    early.playback,
                    "const halted={play:false,playing:false,pause:true,ended:true}[type];"
                ),
                pick(early.times, "type==='seeking'?'moves':"),
                pick(early.playback, plays.as_str()),
                pick(early.playback, "if(halted!==undefined)n._early=halted;"),
            );
            chosen = "if(choice)load[choice]--;";
        }
        // A seek can supersede an earlier command even without a timeupdate action.
        let time_event = early.times && kinds.contains("timeupdate");
        let undone = pick(
            early.playback,
            "&&(halted!==false||load.stop!==(load.plays|0))",
        )
        .to_owned()
            + pick(
                time_event,
                "&&(type!=='timeupdate'||load.moves||!n.seeking)",
            );
        let load = match (early.commands(), early.sources) {
            (true, true) => ",load=n._load??={src:n.getAttribute('src')}",
            (true, false) => ",load=n._load??={}",
            (false, sources) => pick(sources, ",load=n._load"),
        };
        let hold = match (early.playback, time_event) {
            (true, true) => "n._early=halted??currentTime;",
            (true, false) => "n._early=halted;",
            (false, times) => pick(times, "n._early=currentTime;"),
        };
        let sample = pick(self.edits(), "log.sample();");
        let push = pick(module, HELD).to_owned() + "log.push([n,send]);";
        let source = include_str!("control/early-media.js");
        // The part for a changed address contains the one for several files.
        let source = crate::routes::select_template(source, "control.listed", early.listed);
        crate::routes::select_template(&source, "control.sources", early.sources)
            .replace("/*control.types*/", &format!("{:?}", Vec::from_iter(types)))
            .replace("/*control.log*/", choose(self.actions(), "_log", "_media"))
            .replace("/*control.read*/", &read)
            .replace("/*control.values*/", &values)
            .replace("/*control.load*/", load)
            .replace("/*control.choice*/", &choice)
            .replace("/*control.chosen*/", chosen)
            .replace("/*control.undone*/", &undone)
            .replace("/*control.hold*/", hold)
            .replace(
                "/*control.free*/",
                pick(!hold.is_empty(), "n._early=undefined;"),
            )
            .replace("/*control.sample*/", sample)
            .replace("/*control.push*/", &push)
    }
}

/// Inline media controller runtime emitted only when `plan.facts.media.enabled()`, with what the
/// document's early events need.
pub(crate) fn runtime(plan: &Plan, cold: ColdControls) -> String {
    if !plan.facts.media.enabled() {
        return String::new();
    }
    let early = cold.early;
    let selected = crate::commands::selected(plan);
    let commands = selected.picture;
    let auto = plan.facts.media.auto_picture;
    let picture = commands || auto || plan.facts.media.picture_events;
    // A part that stands in another one is chosen first: those for automatic entry stand in the
    // one for requests, and those for pictures and for `autoplay` in the one for early events.
    let source =
        crate::routes::select_template(include_str!("media.js"), "media.auto-picture", auto)
            .replace(
                "/*media.film*/",
                choose(
                    selected.focus,
                    "film ? start(film) : focusById(id, key, start)",
                    "start(film)",
                ),
            );
    let source = crate::routes::select_template(&source, "picture-request", commands || auto);
    let source = crate::routes::select_template(&source, "picture", picture);
    let source = crate::routes::select_template(&source, "picture-command", commands);
    let source = crate::routes::select_template(&source, "media.auto", early.autoplay)
        .replace("/*media.user-start*/", &user_start("el"));
    let source = crate::routes::select_template(&source, "media.routes", plan.router.is_some());
    let source = crate::routes::select_template(&source, "media.early", early.playback);
    let source = crate::routes::select_template(&source, "media.times", early.times);
    let source = crate::routes::select_template(&source, "media.seek", selected.media_seek);
    let source = crate::routes::select_template(&source, "media.loads", early.loads());
    let media = &plan.facts.media;
    let source = crate::routes::select_template(&source, "media.rate", media.rate_events);
    let source = crate::routes::select_template(&source, "media.jump", media.jumps);
    // The part for one part of a file contains the hooks for a list of them.
    let source = crate::routes::select_template(&source, "media.cuts", media.cuts);
    let source = crate::routes::select_template(&source, "media.turns", media.cuts || media.jumps);
    let mut source = crate::routes::select_template(&source, "media.part", media.parts);
    source.push_str(pick(media.cuts, include_str!("media-cuts.js")));
    let sounds = pick(media.sounds, "el.localName==='audio'||");
    let source = crate::routes::select_template(&source, "media.listed", media.listed);
    let source = crate::routes::select_template(&source, "media.session", media.metadata);
    let source = crate::routes::select_template(&source, "media.background", media.background)
        .replace("/*media.sounds*/", sounds);
    let modal = cold.inert != crate::control::Inert::Ancestors;
    let source = crate::routes::select_template(&source, "modal", modal);
    let source = crate::routes::select_template(&source, "leaving", plan.facts.leaving.get().any);
    crate::events::compact_script(&cold.inert.guard(&source))
}

/// Wire `pagehide` teardown into the transactional runtime when media is active.
pub(crate) fn wire(plan: &Plan, mut runtime: String) -> Result<String, String> {
    if !plan.facts.media.enabled() {
        return Ok(runtime);
    }
    runtime.after(
        "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;",
        "mediaDestroyAll();",
    )?;
    Ok(runtime)
}

/// Combine optional `mediaSyncAll()` with `routeSplitCommit()`, `routePresenters()` and `documentHead()` after-patch hooks.
pub(crate) fn after_patch(
    head_nonempty: bool,
    split: bool,
    media: bool,
    presenter: bool,
) -> &'static str {
    match (split, head_nonempty, media, presenter) {
        (true, false, false, _) => "if(parent===r)routeSplitCommit();",
        (true, true, false, _) => "if(parent===r){routeSplitCommit();documentHead();}",
        (true, false, true, _) => "if(parent===r){routeSplitCommit();mediaSyncAll();}",
        (true, true, true, _) => {
            "if(parent===r){routeSplitCommit();mediaSyncAll();documentHead();}"
        }
        (false, false, false, true) => "if(parent===r)routePresenters();",
        (false, true, false, true) => "if(parent===r){routePresenters();documentHead();}",
        (false, false, true, true) => "if(parent===r){routePresenters();mediaSyncAll();}",
        (false, true, true, true) => {
            "if(parent===r){routePresenters();mediaSyncAll();documentHead();}"
        }
        (false, false, true, false) => "if(parent===r)mediaSyncAll();",
        (false, true, true, false) => "if(parent===r){mediaSyncAll();documentHead();}",
        (false, _, false, false) => "",
    }
}

fn push_surface_hooks(plan: &Plan, site: &mut String) {
    site.push_if(
        plan.facts.worlds.has_live_scale(),
        "if(row.worldScale!==undefined)gameScale(node,row.worldScale);",
    );
    site.push_if(
        plan.facts.worlds.reports_navigation(),
        "routeAllocation(node,row);",
    );
    site.push_if(
        plan.facts.worlds.has_live_values(),
        "if(row.worldValues)gameValues(node,row.worldValues);",
    );
    site.push_if(
        plan.facts.worlds.enabled(),
        "if(row.world)worldMount(node,row.world);",
    );
    site.push_if(
        plan.facts.media.enabled(),
        "if(row.media)mediaSync(node,row.media);",
    );
}

/// Append adoption hooks for worlds, media, and app-owned native views.
pub(crate) fn push_adopt_hooks(plan: &Plan, adopt_site: &mut String) {
    push_surface_hooks(plan, adopt_site);
    adopt_site.push_if(
        plan.facts.modules.has_views(),
        "if(row.nativeView)$modMountView(node,row.nativeView);",
    );
}

/// Append per-row mount/update hooks for worlds, media, and app-owned native views.
pub(crate) fn push_row_hooks(plan: &Plan, row_hooks: &mut crate::control_emission::RowHooks) {
    push_surface_hooks(plan, &mut row_hooks.record);
    row_hooks.native_views = plan.facts.modules.has_views();
}

/// Collect surface retirement calls (`worldUnmount`, `mediaUnmount`, `$modUnmountView`) for removed rows.
pub(crate) fn retire_surface_hooks(plan: &Plan) -> String {
    let mut out = String::new();
    out.push_if(
        plan.facts.worlds.reports_navigation(),
        "routeAllocationRemove(node);",
    );
    out.push_if(plan.facts.worlds.enabled(), "worldUnmount(node);");
    out.push_if(plan.facts.media.enabled(), "mediaUnmount(node);");
    out.push_if(plan.facts.modules.has_views(), "$modUnmountView(node);");
    out
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
