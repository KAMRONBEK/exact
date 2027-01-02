//! Installed Linux application format and admission (LLP 1231.000 D1–D2).
#[cfg(feature = "account")]
pub mod account;
#[cfg(feature = "activities")]
pub mod activity;
#[cfg(feature = "app-code")]
pub mod app_code;
mod artwork;
#[cfg(feature = "app-code")]
pub mod bg_names;
#[cfg(feature = "facts")]
pub mod delivery;
#[cfg(feature = "documents")]
pub mod documents;
mod drawn;
mod format;
mod frames;
mod heif;
pub mod hints;
mod images;
mod local;
mod panels;
pub use panels::panels;
mod metadata;
mod motion;
#[cfg(feature = "popover-commands")]
mod popovers;
pub use motion::unplayed;
#[cfg(feature = "bundled-page")]
pub mod page;
#[cfg(feature = "photos")]
pub mod photos;
#[cfg(feature = "picture-cache")]
mod picture_cache;
#[cfg(feature = "picture-cache")]
pub use picture_cache::PictureCache;
mod remote;
#[cfg(feature = "wall-clock")]
pub mod services;
pub mod sounds;
pub mod spelling;
mod streams;
pub mod surfaces;
pub use metadata::{check_dataset, check_dataset_for};
#[cfg(feature = "queries")]
pub mod live;
#[cfg(feature = "providers")]
pub mod providers;
pub mod regions;
#[cfg(feature = "script")]
pub mod script;
#[cfg(feature = "transfers")]
mod transfers;
pub mod videos;
mod vocabulary;
pub mod workspace;
mod world;
pub use world::{provided, Descriptor, World};
pub mod origin;
pub use artwork::illustration;
use exact_core_plan::native_tables::{
    is_popover_hide_action, is_popover_show_action, is_popover_toggle_action,
};
use exact_core_plan::AdmissionSite;
use exact_plan::{BindingKind, Plan};
use exact_schema::{NodeType, PropId, StyleId};
pub use format::{decode, decode_desktop, decode_for, encode, encode_update};
use format::{unpack, unpack_plan, validate_header};
pub use frames::iframe;
pub use heif::{heif, heif_fits, heif_size, scaled, PACKAGED_EDGE};
#[cfg(feature = "pasted")]
pub use images::pasted;
#[cfg(feature = "photos")]
pub use images::{copied_png, copied_raster};
pub use images::{
    large_jpeg, open_window, origin as http_origin, own_dimensions, own_file, own_raster,
    own_still, packaged_sources, plain_size, png, png_pixels, raster, sources as image_sources,
    stand_in, still, still_size, svg, Images, Raster, Still, SOURCE_PICTURE, STILL_BYTES,
};
pub use local::{Binding, Row};
pub use remote::{
    asks_by_post, invalid_socket_url, leaves_for, loopback_client, names_client, read_url,
    reads_with_headers, request_headers, request_origin, request_url, socket_url, transport,
    web_link, Transport, HEADERS_REPAIR, LOOPBACK_CLIENT_HEADER,
};
use remote::{network, window_sources};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
pub use streams::{
    declared_url, sends_headers, socket_message, sockets, SOCKETS, SOCKETS_REPAIR, STREAMS,
    STREAMS_REPAIR,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub id: String,
    pub name: String,
    pub dev: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<World>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<surfaces::Surfaces>,
    #[cfg(feature = "app-code")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_code: Option<app_code::AppCode>,
    /// A line for each stream that `event_streams` declares. It starts with the resource. The build
    /// replaces it with the row that the engine reads (LLP 1016.000 D11).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub streams: String,
    /// The sources of app.ts that share the client of `dataActor` (LLP 1192 D1).
    #[cfg(feature = "data-actor")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_actor: Vec<String>,
    /// The `fs.read` lines of app.ts, for the app files that a link drags out.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drag_reads: String,
    /// Restored only by the linked registry after matching the package schema.
    #[serde(skip)]
    pub regions: Option<regions::Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<workspace::Workspace>,
    pub binding: Option<Binding>,
    /// Carried as the binary payload, never as a second copy in the header.
    #[serde(skip)]
    pub payload: Option<Payload>,
    #[serde(default, skip_serializing_if = "Images::empty")]
    pub images: Images,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub vectors: std::collections::BTreeMap<u32, Vec<u8>>,
    /// How long hover and keyboard focus wait before they open a hint.
    #[serde(default, skip_serializing_if = "hints::unset")]
    pub hint_delays: hints::Delays,
    /// Whether the app chose the uniform renderer, which is in a program linked for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uniform: bool,
    /// Set in an app with updates at the next launch that has `decorations`. Its window draws them
    /// without the commands of other windows. Only the decoder of updates takes a package with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updated_ranges: bool,
}
#[derive(Clone, Debug)]
pub enum Payload {
    #[cfg(feature = "providers")]
    Providers(providers::Linked),
    #[cfg(feature = "activities")]
    Activities(Vec<activity::Placement>),
    #[cfg(feature = "activity-queries")]
    ActivityQueries(Vec<activity::Placement>, live::Receipt),
    #[cfg(feature = "facts")]
    Facts(Option<delivery::Identity>),
    #[cfg(feature = "signed-live")]
    Live(delivery::Handoff),
    #[cfg(feature = "queries")]
    Queries(live::Receipt),
    #[cfg(feature = "script")]
    Script(Vec<u8>),
    #[cfg(feature = "documents")]
    Documents(Box<documents::Binding>, Vec<u8>),
    #[cfg(feature = "script")]
    DeviceScript(Vec<u8>, Vec<u8>),
    Device(Vec<u8>),
    #[cfg(feature = "account")]
    Account(Box<account::Account>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    #[cfg(feature = "providers")]
    Providers,
    #[cfg(feature = "activities")]
    Activities,
    #[cfg(feature = "activity-queries")]
    ActivityQueries,
    #[cfg(feature = "drawing-activities")]
    DrawingActivities,
    #[cfg(feature = "wall-clock")]
    TimedFacts,
    #[cfg(feature = "wall-clock")]
    TimedCommands,
    #[cfg(feature = "facts")]
    Facts,
    #[cfg(feature = "signed-live")]
    Live,
    #[cfg(feature = "queries")]
    Queries,
    #[cfg(feature = "query-clock")]
    TimedQueries,
    /// Rust queries in the windows of `Commands`, with the clock.
    #[cfg(feature = "query-clock")]
    QueryCommands,
    #[cfg(feature = "account")]
    Account,
    #[cfg(all(feature = "account", feature = "script"))]
    AccountScript,
    #[cfg(feature = "account")]
    AccountCommands,
    #[cfg(feature = "script")]
    Script,
    /// As `Script`, for an app.ts that sends requests.
    #[cfg(feature = "script")]
    ScriptHttp,
    /// An app.ts whose `dataActor` keeps a client, with whatever its window needs.
    #[cfg(feature = "data-actor")]
    ScriptActor,
    #[cfg(feature = "app-code")]
    AppCode,
    #[cfg(feature = "app-code")]
    AppCodeHttp,
    #[cfg(all(feature = "script", feature = "app-code"))]
    ScriptAppCode,
    #[cfg(all(feature = "script", feature = "app-code"))]
    ScriptAppCodeHttp,
    #[cfg(feature = "documents")]
    Documents,
    Regions,
    Plain,
    Transfer,
    DataTransfer(DataWindow),
    Commands,
    World(World),
    Origin,
    #[cfg(feature = "script")]
    OriginScript,
    /// As `OriginScript`, for an app.ts that sends requests.
    #[cfg(feature = "script")]
    OriginScriptHttp,
    /// As `OriginScript`, for an app.ts whose `dataActor` keeps a client.
    #[cfg(feature = "data-actor")]
    OriginScriptActor,
    OriginCommands,
    Motion,
    MotionWindow(MotionWindow),
    Local,
    Reads,
    Sends,
    LocalCommands,
    ReadsCommands,
    SendsCommands,
}

mod window;
#[cfg(any(feature = "activities", feature = "signed-live"))]
pub(crate) use window::recolours;
pub use window::{
    before_unload, desktop_links, keydown, moves, opened, opens_browser, reads_page, status_item,
    window_links,
};
use window::{command_control, interactions, key_routes, Interactions};

pub use presenter::{
    clock, context_menus, context_part, context_presenter, field_groups, keeps_pictures,
    links_windows, menus, module_commands, opens_windows, popover_actions, reads_formats,
    shares_collection, sidebar, unsupported, DataWindow, MotionWindow, CLIENT, CLIENT_REPAIR,
    CLOCK, CLOCK_REPAIR, COLLECTION_WINDOWS, COLLECTION_WINDOWS_REPAIR, CONTEXT, CONTEXT_REPAIR,
    DECORATIONS, DECORATIONS_REPAIR, DROP_REPAIR, HIDE_REPAIR, LINKS, LINKS_REPAIR, OPEN_REPAIR,
    OPEN_REPLY_REPAIR, ORIENTATION, ORIENTATION_REPAIR, PICTURES, PICTURES_REPAIR, POPOVERS,
    POPOVERS_REPAIR, READER, READER_REPAIR, REFRESH, REFRESH_REPAIR, SIDEBAR, SIDEBAR_REPAIR,
    TRANSFERS, TRANSFERS_REPAIR, TRAY, TRAY_REPAIR,
};
use presenter::{package_protocol, viewport_only, COLLECTION_MENUS};
mod presenter;

mod folders;
pub use folders::{app_dir, desktop_app_dir, xdg_root};

pub fn describe(root: &Path, plan: &Plan, dev: bool) -> Result<App, Refusals> {
    describe_inner(root, plan, dev, None)
}

/// The app's `app.json`, or null without one. The command line, which links the compiler, reads the
/// chosen variant.
pub fn manifest(root: &Path) -> Result<serde_json::Value, String> {
    let path = root.join("app.json");
    let json = match fs::read(&path) {
        Ok(raw) => serde_json::from_slice::<serde_json::Value>(&raw)
            .map_err(|e| format!("app.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Value::Null,
        Err(e) => return Err(format!("app.json: {e}")),
    };
    #[cfg(feature = "activity-compiler")]
    let json = {
        let mut json = json;
        contract::apply_variant(&mut json)?;
        json
    };
    Ok(json)
}

fn describe_inner(
    root: &Path,
    plan: &Plan,
    dev: bool,
    payload: Option<Payload>,
) -> Result<App, Refusals> {
    #[cfg(feature = "app-code")]
    return describe_with_app_code(root, plan, dev, payload, None);
    #[cfg(not(feature = "app-code"))]
    describe_build(root, plan, dev, payload, false)
}

#[cfg(feature = "app-code")]
fn describe_with_app_code(
    root: &Path,
    plan: &Plan,
    dev: bool,
    payload: Option<Payload>,
    app_code: Option<app_code::AppCode>,
) -> Result<App, Refusals> {
    describe_build(root, plan, dev, payload, false, app_code)
}

fn describe_build(
    root: &Path,
    plan: &Plan,
    dev: bool,
    payload: Option<Payload>,
    updated_ranges: bool,
    #[cfg(feature = "app-code")] app_code: Option<app_code::AppCode>,
) -> Result<App, Refusals> {
    let mut documents = std::collections::BTreeMap::new();
    if iframe(plan) && !metadata::has_page(payload.as_ref()) {
        documents = frames::documents(plan, root)?;
    }
    let json = manifest(root)?;
    #[cfg(feature = "documents")]
    {
        let expected = match &payload {
            Some(Payload::Documents(binding, _)) => Some(binding.as_ref()),
            _ => None,
        };
        if documents::declared(root, plan, &json)?.as_ref() != expected {
            return Err(
                "Use the Linux document presenter for host.linux.store with app code or app.ts"
                    .into(),
            );
        }
    }
    let app = json.get("app").unwrap_or(&json);
    let declared = app["id"].as_str();
    let id = declared.unwrap_or("local.exact.app").to_string();
    let name = app["name"].as_str().unwrap_or("Exact").to_string();
    if !json.is_null() && app["id"].as_str().is_none() {
        return Err("set app.id in app.json to a unique dotted id".into());
    }
    if payload.is_some() && app["id"].as_str().is_none() {
        return Err("set app.id for a Linux app with a bundled provider".into());
    }
    let mut local = None;
    if let Some(binding) = json.pointer("/host/linux/local") {
        if app["id"].as_str().is_none() {
            return Err("local storage requires an explicit app id".into());
        }
        local = Some(Binding::read(root, binding)?);
    }
    let mut vectors = std::collections::BTreeMap::new();
    if exact_core_link::plan_uses_vectors(plan) {
        let (records, errors) =
            exact_vector::lower::lower_catalogue(plan, None, exact_vector::Catalogue::Desktop);
        if let Some(error) = errors.first() {
            let message = format!("SVG site {}: {}. {}", error.site, error.what, error.fix);
            return Err(message.into());
        }
        for item in records {
            vectors.insert(item.site, item.encode()?);
        }
    }
    let uniform = json["renderer"] == "uniform";
    let mut app = App {
        world: provided(&json)?,
        surfaces: surfaces::Surfaces::declared(&json, plan),
        #[cfg(feature = "app-code")]
        app_code,
        streams: streams::names(&json, plan),
        #[cfg(feature = "data-actor")]
        data_actor: {
            // The compiler refuses a name that no platform's Contract calls.
            let calls = exact_core_plan::app_sources(plan);
            let mut names = strings(&json["dataActor"]["sources"]);
            names.retain(|name| calls.contains(name));
            names
        },
        drag_reads: String::new(),
        regions: regions::request(&json)?,
        images: Images::collect(root, plan, (payload.as_ref(), uniform))?,
        vectors,
        hint_delays: hints::delays(&json, plan)?,
        uniform,
        updated_ranges,
        id,
        name,
        workspace: workspace::Workspace::read(&json)?,
        binding: local,
        payload,
        dev,
    };
    #[cfg(feature = "picture-cache")]
    {
        app.images.cache = PictureCache::read(&json["host"]["linux"])?;
    }
    let saves = app.provider(plan).submits() || plan.root_settings_required();
    if declared.is_none() && (saves || frames::keeps(plan)) {
        return Err("set app.id in app.json so that what this Linux app saves is its own".into());
    }
    app.images.documents = documents;
    if let Some(profile) = app.regions {
        profile.validate(&app, plan)?;
    }
    admit::<true, true>(&mut app, plan)?;
    videos::held(root, plan)?;
    Ok(app)
}

#[cfg(feature = "data-actor")]
fn strings(rows: &serde_json::Value) -> Vec<String> {
    let rows = rows.as_array().into_iter().flatten();
    rows.filter_map(|row| row.as_str().map(str::to_owned))
        .collect()
}

/// Prefer the GTK theme for these roles. Other portable symbols use their baked paths.
pub fn symbol(source: &str) -> Option<&'static str> {
    Some(match source.strip_prefix("symbol:")? {
        "star-fill" => "starred-symbolic",
        "alert" => "dialog-warning-symbolic",
        "add" => "list-add-symbolic",
        "remove" => "list-remove-symbolic",
        "search" => "edit-find-symbolic",
        "close" => "window-close-symbolic",
        "back" => "go-previous-symbolic",
        "forward" => "go-next-symbolic",
        "delete" => "user-trash-symbolic",
        "edit" => "document-edit-symbolic",
        "save" => "document-save-symbolic",
        "settings" => "emblem-system-symbolic",
        "refresh" => "view-refresh-symbolic",
        "home" => "go-home-symbolic",
        // What the compiler draws before the summary of a `details`.
        "sf/arrowtriangle.forward.fill" => "pan-end-symbolic",
        "sf/arrowtriangle.down.fill" => "pan-down-symbolic",
        _ => return None,
    })
}

mod refusal;
use refusal::{desktop_cursor, plain_border, BORDER_REPAIR, CURSOR_REPAIR};
pub use refusal::{navigation_split, Refusal, Refusals};

mod gestures;
use gestures::gesture_kind;
use gestures::sheet_transitions;
pub use gestures::*;

fn admit<const MOTION: bool, const DATA: bool>(app: &mut App, p: &Plan) -> Result<(), Refusals> {
    if exact_core_plan::host_facts::navigation_reader(p).is_some() {
        return Err(format!("Linux {}", exact_core_plan::host_facts::NAVIGATION_REMEDY).into());
    }
    presenter::check_geometry(p)?;
    if app.id.len() > 120
        || !app.id.contains('.')
        || app.id.split('.').any(|s| {
            s.is_empty()
                || !s.as_bytes()[0].is_ascii_lowercase()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        || app.name.trim().is_empty()
        || app.name.contains(['\\', '\n', '\r', '\0'])
    {
        return Err("use a lowercase dotted app id and a single-line app name".into());
    }
    // The .json suffix must fit in the same 255-byte file name.
    for slot in p.slots.iter().filter(|s| s.persist) {
        let name = p.str(slot.name);
        if name.len() > 250 || name.contains(['/', '\0']) {
            return Err(
                "Use a Linux persist state name of at most 250 bytes without a slash or NUL."
                    .into(),
            );
        }
    }
    app.images.check(p, (app.payload.as_ref(), app.uniform))?;
    #[cfg(feature = "photos")]
    app.images.photos.check(p)?;
    let presenter = app.provider(p);
    #[cfg(feature = "picture-cache")]
    if let Some(cache) = &app.images.cache {
        if app.id == "local.exact.app" {
            return Err("Set a unique app.id in app.json for pictureCache.".into());
        }
        app.keeps(cache, p, presenter)?;
    }
    if exact_core_plan::native_tables::root_before_unload(p).map_err(|e| format!("Linux {e}"))? {
        let ordinary = presenter.before_unload();
        #[cfg(feature = "providers")]
        let ordinary = ordinary
            || matches!(&app.payload, Some(Payload::Providers(data)) if data.collection.is_none() && !providers::reminders(p));
        if !ordinary {
            return Err(presenter::BEFORE_UNLOAD_REFUSAL.into());
        }
    }
    #[cfg(feature = "data-actor")]
    if !app.data_actor.is_empty() {
        if !presenter.keeps_client() {
            return Err("This Linux window has no place for the client of `dataActor`. Remove `dataActor` from app.json for this Linux app.".into());
        }
        script::names_sources(app, p)?;
    }
    streams::admit(app, presenter)?;
    if cfg!(not(feature = "wall-clock")) && clock(app, p) {
        return Err(CLOCK_REPAIR.into());
    }
    let uses_transfers = exact_core_plan::native_tables::plan_uses_transfers(p);
    if uses_transfers {
        #[cfg(not(feature = "transfers"))]
        return Err("Linux transfers need a transfer presenter".into());
        #[cfg(feature = "transfers")]
        {
            let moves = interactions(p, false).motion;
            if moves || !presenter.drags(app) && !presenter.query_drops(app) {
                return Err(transfers::refusal(p).into());
            }
        }
    }
    #[cfg(feature = "drawing-activities")]
    let drawing = presenter.has_drawing();
    #[cfg(not(feature = "drawing-activities"))]
    let drawing = false;
    if cfg!(not(feature = "pull-refresh")) && exact_core_link::plan_uses_refresh(p) {
        return Err(presenter::REFRESH_REPAIR.into());
    }
    let ranges = app.draws_ranges(p);
    if cfg!(not(feature = "field-decorations")) && ranges {
        return Err(presenter::DECORATIONS_REPAIR.into());
    }
    let Interactions {
        motion,
        drags,
        collection_commands,
        other_commands,
    } = match ranges {
        true => window::beside_decorations(p, drawing),
        false => interactions(p, drawing),
    };
    #[cfg(feature = "query-clock")]
    if cfg!(not(feature = "query-motion")) && motion && presenter.query_window() {
        return Err(live::MOTION_REPAIR.into());
    }
    if MOTION {
        motion::owned(app, p, presenter, drags)?;
    }
    if motion && (!MOTION || !motion::plays(app, presenter)) {
        return Err("wrong Linux host or launch mode".into());
    }
    if !DATA
        && presenter.base() != Provider::Commands
        && app.payload.is_none()
        && (app.binding.is_some()
            || !viewport_only(p, app.surfaces.is_some())
            || app.images.remote())
    {
        return Err("Linux application requires a data provider".into());
    }
    let collection = presenter.collection();
    #[cfg(feature = "providers")]
    let collection = if let Some(row) = providers::WindowServices::for_app(app, p) {
        row.check(p, app.images.remote())?;
        row.collection()
    } else {
        collection
    };
    if collection && presenter::editor_answers(p) {
        return Err(presenter::ANSWERS_REFUSAL.into());
    }
    if context_menus(p) && (collection && !COLLECTION_MENUS || !presenter.context_menus()) {
        return Err("This Linux window has no context menus. Remove contextmenu and contextPopover and put the actions on buttons.".into());
    }
    if panels(p) && (collection && !COLLECTION_MENUS || !presenter.context_menus()) {
        return Err(panels::REFUSAL.into());
    }
    #[cfg(feature = "popover-commands")]
    if popovers::used(p) {
        if collection && !COLLECTION_MENUS || !presenter.context_menus() {
            return Err(popovers::REFUSAL.into());
        }
        popovers::check(p, &hints::named(p))?;
    }
    if cfg!(not(feature = "context-menus")) && context_presenter(p) && presenter.queries() {
        return Err(CONTEXT_REPAIR.into());
    }
    if status_item(p) {
        if cfg!(not(feature = "tray")) {
            return Err(TRAY_REPAIR.into());
        }
        if !presenter.status_items() {
            return Err(presenter::STATUS_REFUSAL.into());
        }
    }
    let module_commands = module_commands(app, p);
    let sends =
        presenter.sends_pointers() || module_commands || collection && cfg!(feature = "commands");
    if presenter::takes_pointers(p) && !sends {
        return Err(presenter::POINTER_REFUSAL.into());
    }
    if presenter::text_selection(p) && !sends {
        return Err(presenter::SELECTION_REFUSAL.into());
    }
    let opens = cfg!(not(feature = "web-links")) || presenter.sends_pointers() || module_commands;
    if collection_commands || other_commands || app.workspace.is_some() {
        match presenter.base() {
            Provider::Commands => {}
            _ if module_commands && app.workspace.is_none() => {}
            _ if collection && !other_commands && app.workspace.is_none() => {}
            _ if collection && opens_windows(p) && app.workspace.is_none() => {
                presenter::opens_beside_records(app, p)?
            }
            provider if DATA && provider.data_commands() => {}
            #[cfg(feature = "wall-clock")]
            _ if presenter == Provider::TimedCommands => {}
            #[cfg(feature = "query-clock")]
            _ if presenter == Provider::QueryCommands => {}
            #[cfg(feature = "script")]
            Provider::Script => {}
            #[cfg(feature = "documents")]
            Provider::Documents => {}
            #[cfg(feature = "app-code")]
            Provider::AppCode => {}
            #[cfg(all(feature = "script", feature = "app-code"))]
            Provider::ScriptAppCode => {}
            _ if !ranges && exact_core_plan::field_decorations(p) => {
                return Err(presenter::DECORATIONS_REFUSAL.into())
            }
            _ => return Err("Linux commands require a command or TypeScript presenter".into()),
        }
        if let Some(workspace) = &app.workspace {
            workspace.validate(p)?;
        }
    }
    if let Some(world) = app.world {
        let game = world.descriptor();
        if keydown(p) {
            return Err(presenter::GAME_KEYS_REFUSAL.into());
        }
        if exact_core_plan::host_facts::reads_frames(p) {
            return Err(
                "A Linux game cannot read `exactFrames()`. Remove it from the game's Linux entry."
                    .into(),
            );
        }
        let images = &app.images.files;
        if app.payload.is_some()
            || app.binding.is_some()
            || motion
            || app.images.remote()
            || images.keys().any(|key| !key.starts_with("symbol:"))
            || !app.vectors.is_empty()
            || p.sources
                .iter()
                .any(|s| p.str(s.name) != "exactSurface" && !game.takes_send(p.str(s.name)))
            || !p.fetches.is_empty()
        {
            return Err("a Linux game needs a self-contained Contract HUD".into());
        }
        presenter::refuse_close(p)?;
        game.admit(p)?;
    }
    #[cfg(feature = "providers")]
    let linked = presenter == Provider::Providers;
    #[cfg(not(feature = "providers"))]
    let linked = false;
    let shows_remote = linked || presenter.query_window() || presenter.signs_in();
    if app.payload.is_some()
        && (app.id != p.app_id || app.binding.is_some() || (!shows_remote && app.images.remote()))
    {
        return Err(
            "Linux bundled providers require the declared app identity and no other provider"
                .into(),
        );
    }
    if app.images.remote() && app.binding.is_some() {
        return Err("a Linux local binding cannot open a network image".into());
    }
    surfaces::admit(app, p)?;
    sounds::admit(app, p)?;
    let window = |links| window::opened(p, links, opens, app.uniform);
    let links = match &app.payload {
        #[cfg(feature = "signed-live")]
        Some(Payload::Live(_)) => delivery::live_links(app.uniform),
        #[cfg(all(feature = "signed-live", feature = "drawing-activities"))]
        Some(Payload::ActivityQueries(_, r)) if r.live_drawing() => {
            delivery::live_links(app.uniform)
        }
        #[cfg(feature = "account")]
        Some(Payload::Account(_)) => window(account::links(p)),
        #[cfg(feature = "providers")]
        Some(Payload::Providers(_)) => window(providers::links(p)),
        _ => window(window_links(p)),
    };
    let missing = links.admit(p)?.missing;
    if !missing.is_empty() {
        return Err(unsupported(&missing).into());
    }
    #[cfg(feature = "field-decorations")]
    presenter::decorations(p)?;
    videos::admit(app, p)?;
    #[cfg(feature = "transfers")]
    if uses_transfers {
        transfers::validate(p, presenter.query_drops(app))?;
    }
    frames::check_moves(p)?;
    if !linked
        && (!p.modules.is_empty()
            || p.views
                .iter()
                .any(|v| p.str(v.package).starts_with("local/")))
    {
        return Err("Linux needs native implementations of the app-owned modules. Use an entry without those packages on this host.".into());
    }
    if !p.tools.is_empty()
        || (app.world.is_none() && app.surfaces.is_none() && !drawing && !p.surfaces.is_empty())
    {
        return Err(
            "Linux alpha supports static controls without tools or embedded surfaces".into(),
        );
    }
    if MOTION {
        motion::check(p)?;
    }
    #[cfg(feature = "wall-clock")]
    let timed = services::check(app, p)?;
    let mut roots = 0;
    let mut documents = 0;
    let sheets = sheet_transitions(p)?;
    let mut grips = std::collections::BTreeSet::new();
    let mut held = std::collections::BTreeSet::new();
    let mut photo_scales = std::collections::BTreeSet::new();
    let mut gestured = std::collections::BTreeSet::new();
    let mut panes = std::collections::BTreeSet::new();
    let mut apart = std::collections::BTreeSet::new();
    let mut search_tabs = std::collections::BTreeSet::new();
    let page = metadata::has_page(app.payload.as_ref());
    let hints = hints::named(p);
    // The style sheet of a widget draws a hover look. No look needs a row checked here: Linux
    // draws none for the focus, and leaves out a property that it cannot draw.
    let looks = p.looks.iter().flat_map(|l| l.bindings.iter());
    let mut checked_bindings: std::collections::BTreeSet<_> = looks.map(|id| id.0).collect();
    let mut admit_node = |site: usize, n: exact_plan::NodesRow| -> Result<(), String> {
        let kind = NodeType::from_wire(n.node_type).ok_or("unknown node kind")?;
        let mut control = None;
        if presenter::hears_pointer(p, &n) {
            held.extend(n.bindings.iter().map(|id| id.0));
        }
        let prop_value = |id: PropId| {
            n.bindings
                .iter()
                .map(|k| p.binding(k))
                .find(|b| b.kind == BindingKind::Prop && b.id == id as u16)
        };
        let literal = |id: PropId, value: &str| {
            prop_value(id).is_some_and(|b| {
                exact_core_plan::literal_value(p, &b)
                    .as_ref()
                    .and_then(|v| v.as_str())
                    == Some(value)
            })
        };
        let text = |id: PropId| {
            prop_value(id)
                .and_then(|b| exact_core_plan::direct(p.code(b.expr), exact_plan::Opcode::Str))
                .map(|id| p.str(exact_plan::StrId(id)))
        };
        let target_action = |is: fn(&str) -> bool| {
            let action = prop_value(PropId::Popovertargetaction);
            let action = action.and_then(|b| exact_core_plan::literal_value(p, &b));
            action.is_some_and(|v| v.as_str().is_some_and(is))
        };
        let hint = presenter != Provider::Regions
            && matches!(kind, NodeType::View | NodeType::Text)
            && text(PropId::Id).is_some_and(|id| hints.contains(id))
            && (literal(PropId::Popover, "hint")
                || (literal(PropId::Popover, "manual")
                    && text(PropId::AccessibilityRole)
                        .is_some_and(|role| exact_core_plan::has_role_token(role, "tooltip"))));
        let root = !hint && prop_value(PropId::Popover).is_some();
        let target = prop_value(PropId::Popovertarget).is_some();
        let action = prop_value(PropId::Popovertargetaction).is_some();
        let popup = prop_value(PropId::AccessibilityHasPopup).is_some();
        let area = n
            .bindings
            .iter()
            .map(|id| p.binding(id))
            .find(|b| b.kind == BindingKind::Style && b.id == StyleId::PositionArea as u16);
        let button = kind == NodeType::Pressable
            || (kind == NodeType::Control && literal(PropId::Type, "button"));
        if collection {
            let command = prop_value(PropId::Command).is_some();
            if command != prop_value(PropId::Commandfor).is_some() || (command && !button) {
                return Err("A collection dialog command needs a button and commandfor".into());
            }
            let placement = prop_value(PropId::MenuPlacement);
            let status = COLLECTION_MENUS
                && placement.as_ref().is_some_and(|b| {
                    exact_core_plan::native_tables::binding_uses_menu_placement(p, b, "status")
                });
            if (placement.is_some() || prop_value(PropId::AccessibilityKeyShortcuts).is_some())
                && (!button
                    || (!command
                        && !(COLLECTION_MENUS && target)
                        && !status
                        && !n
                            .handlers
                            .iter()
                            .any(|i| p.handler(i).event == exact_plan::EventKind::Press)))
            {
                return Err("A collection menu item or shortcut needs a button with an action, menu or dialog command".into());
            }
        }
        if let Some(b) = prop_value(PropId::Popovertarget).filter(|_| !hints.is_empty()) {
            hints::check_target(p, &b, &hints)?;
        }
        let placed = area.is_none_or(|b| {
            exact_core_plan::literal_value(p, &b)
                .and_then(|v| exact_schema::PositionArea::from_name(v.as_str()?.trim()))
                .is_some()
        });
        if hint && !placed {
            return Err("Give a Linux hint a literal position-area".into());
        }
        let named = prop_value(PropId::PositionAnchor).is_some();
        if hint && named {
            return Err("A Linux hint opens at its element. Remove position-anchor".into());
        }
        if hint || root {
            // The window draws the platform's surface of a hint or a panel.
            let surface = |k: &exact_plan::BindingsId| {
                let b = p.binding(*k);
                b.kind == BindingKind::Prop && b.id == PropId::DefaultSurface as u16
            };
            checked_bindings.extend(n.bindings.iter().filter(surface).map(|k| k.0));
        }
        if root || target || action || popup || named || (area.is_some() && !hint) {
            if collection && !COLLECTION_MENUS {
                return Err("Use buttons without popover menus in a Linux collection.".into());
            }
            if presenter == Provider::Regions
                || root && !panels::opens(p, &n, kind)
                || !root && !target
                || (area.is_some() && !(root && placed))
                || (target
                    && (!button
                        || prop_value(PropId::Href).is_some()
                        || prop_value(PropId::Command).is_some()))
                || (action
                    && (!target
                        || !target_action(is_popover_hide_action)
                            && !(cfg!(feature = "popover-commands")
                                && (target_action(is_popover_show_action)
                                    || target_action(is_popover_toggle_action)))))
                || (popup && (!target || !literal(PropId::AccessibilityHasPopup, "menu")))
            {
                return Err(panels::REPAIR.into());
            }
        }
        let has = |prop| {
            (n.bindings.iter().map(|id| p.binding(id)))
                .any(|b| b.kind == BindingKind::Prop && b.id == prop as u16)
        };
        if exact_core_plan::opens_apart(p, &n, &["https://"]) {
            apart.extend(n.bindings.iter().map(|id| id.0));
        }
        if exact_core_plan::marks_search_tab(p, &n) {
            search_tabs.extend(n.bindings.iter().map(|id| id.0));
        }
        if has(PropId::NavigationKey) && !has(PropId::NavigationBack) {
            panes.extend(n.bindings.iter().map(|id| id.0));
        }
        if exact_core_plan::lists::follows_unwindowed_end(p, exact_plan::NodesId(site as u32)) {
            return Err("Linux follows the end of a virtualized list only. Put the rows in a `list virtualized=true`, or remove `scrollFollowEnd` from the Linux entry.".into());
        }
        for id in n.bindings.iter() {
            let prop = p.binding(id);
            if prop.kind != BindingKind::Prop {
                continue;
            }
            match PropId::from_wire(prop.id) {
                Some(PropId::TabIndex) => {
                    let presses = button
                        || kind == NodeType::View && exact_core_plan::has_press_action(p, &n);
                    if !(presses && refusal::button_stop(p, &prop))
                        && (kind != NodeType::View
                            || literal(PropId::SemanticTag, "dialog")
                            || has(PropId::Popover)
                            || exact_core_plan::binding_literal_value(p, &prop)
                                != Some(exact_plan::Value::Number(0.)))
                    {
                        return Err("On Linux, put literal `tabindex=0` on an ordinary view, `0` or `-1` on a button or a view with `press`, or remove `tabindex`.".into());
                    }
                    checked_bindings.insert(id.0);
                }
                Some(PropId::Type) if kind == NodeType::Control => {
                    control = exact_core_plan::direct(p.code(prop.expr), exact_plan::Opcode::Str)
                        .map(|id| p.str(exact_plan::StrId(id)));
                }
                Some(PropId::MenuKeys | PropId::MenuRemove | PropId::MenuPlacement) => {
                    exact_core_plan::direct(p.code(prop.expr), exact_plan::Opcode::Str)
                        .ok_or("Linux menu policy must be literal")?;
                }
                Some(PropId::ReorderFor | PropId::HeightDragFor) => {
                    if !MOTION || kind != NodeType::View {
                        return Err("Linux drag handles need a container".into());
                    }
                    grips.extend(n.bindings.iter().map(|id| id.0));
                }
                Some(PropId::ReorderGroup) if !MOTION || kind != NodeType::List => {
                    return Err("Linux reorder groups need a virtual list".into())
                }
                Some(PropId::Hatch) => {
                    let name = exact_core_plan::direct(p.code(prop.expr), exact_plan::Opcode::Str)
                        .map(|s| p.str(exact_plan::StrId(s)))
                        .ok_or("Linux needs a declared literal hatch")?;
                    if p.handles_hatch(name, "linux")
                        || !p
                            .hatches
                            .iter()
                            .any(|h| p.str(h.word) == name && h.platforms != 0)
                    {
                        return Err(format!("No Linux fallback for hatch {name:?}"));
                    }
                }
                Some(PropId::Dataset) => {
                    if metadata::passive(p, prop.expr).is_some() {
                        continue;
                    }
                    if kind != NodeType::View || !MOTION {
                        return Err("Linux gesture needs a container and the motion runner".into());
                    }
                    let gesture = exact_core_link::literal_gesture(p, &prop)
                        .and_then(gesture_kind)
                        .ok_or("Linux needs a supported literal gesture on each target")?;
                    gestured.extend(n.bindings.iter().map(|id| id.0));
                    if gesture == Gesture::Photo {
                        photo_scales.extend(n.bindings.iter().map(|id| id.0));
                    }
                }
                _ => {}
            }
        }
        #[cfg(feature = "commands")]
        if control == Some("file") {
            checked_bindings.extend(n.bindings.iter().filter_map(|id| {
                let b = p.binding(id);
                (b.kind == BindingKind::Prop
                    && matches!(
                        PropId::from_wire(b.id),
                        Some(PropId::Accept | PropId::Multiple | PropId::Webkitdirectory)
                    ))
                .then_some(id.0)
            }));
        }
        if control == Some("range") {
            let list = |id: &exact_plan::BindingsId| {
                let b = p.binding(*id);
                b.kind == BindingKind::Prop && b.id == PropId::List as u16
            };
            checked_bindings.extend(n.bindings.iter().filter(list).map(|id| id.0));
        }
        let ignored = |id: &exact_plan::BindingsId| {
            let b = p.binding(*id);
            surfaces::ignores(app, kind, &b)
                || videos::takes(p, &n, &b)
                || exact_core_plan::presentation::optional_sidebar(p, &n, &b)
                || app.uniform && drawn::draws(p, kind, control, &b)
        };
        checked_bindings.extend(n.bindings.iter().filter(ignored).map(|id| id.0));
        if kind == NodeType::Control
            && !control
                .is_some_and(|name| matches!(name, "button" | "progress") || command_control(name))
        {
            return Err("unsupported Linux control type".into());
        }
        if matches!(
            exact_scene::kind_of_schema(kind, None),
            Some(exact_scene::Kind::Svg | exact_scene::Kind::SvgPart)
        ) {
            if kind == NodeType::Svg {
                let record = app
                    .vectors
                    .get(&(site as u32))
                    .ok_or("missing Linux vector record")?;
                exact_vector::shapes::Drawing::read(record)?;
                roots += 1;
            }
            // The shared vector compiler checks the SVG vocabulary and
            // emits bounded geometry. No shape is a separate GTK widget.
            checked_bindings.extend(n.bindings.iter().map(|id| id.0));
            return Ok(());
        }
        if kind == NodeType::WebView {
            if !page && !frames::shows(app) {
                return Err(frames::REFUSAL.into());
            }
            if !page && cfg!(not(feature = "reader")) {
                return Err(READER_REPAIR.into());
            }
            if !page && exact_core_link::reader::names_file(p, &n) {
                if !app.images.documents.contains_key(&(site as u32 + 1)) {
                    return Err("missing Linux document".into());
                }
                documents += 1;
            }
            checked_bindings.extend(metadata::page_bindings(p, n));
            return Ok(());
        }
        if !matches!(
            kind,
            NodeType::View
                | NodeType::Text
                | NodeType::TextInput
                | NodeType::Control
                | NodeType::Pressable
                | NodeType::ScrollView
                | NodeType::List
                | NodeType::Image
                | NodeType::Head
        ) && !(linked && kind == NodeType::NativeView)
            && !((app.world.is_some() || app.surfaces.is_some() || drawing)
                && kind == NodeType::Canvas)
        {
            if kind == NodeType::Video && !exact_core_plan::native_tables::is_audio(p, &n) {
                return Ok(());
            }
            return Err(format!("Linux alpha does not support {}", kind.name()));
        }
        Ok(())
    };
    let mut refusals = Refusals::default();
    for (index, n) in p.nodes.iter().enumerate() {
        let site = AdmissionSite::Node(exact_plan::NodesId(index as u32));
        refusals.check(site, admit_node(index, n));
    }
    refusals.finish()?;
    if roots != app.vectors.len() {
        return Err("unexpected Linux vector record".into());
    }
    if documents != app.images.documents.len() {
        return Err("unexpected Linux document".into());
    }
    // The compiler marks an option with two texts by its rows. A `textarea` is refused them.
    checked_bindings.extend(
        exact_core_plan::option_lines(p)
            .flat_map(|id| p.node(id).bindings.iter())
            .filter(|&id| exact_core_plan::BindingKey::is_prop(&p.binding(id), PropId::Rows))
            .map(|id| id.0),
    );
    checked_bindings.extend(exact_core_plan::spin_values(p).map(|id| id.0));
    let admit_binding = |index: usize, b: exact_plan::BindingsRow| -> Result<(), String> {
        if checked_bindings.contains(&(index as u32)) {
            return Ok(());
        }
        match b.kind {
            BindingKind::Style => {
                use StyleId::*;
                let style = StyleId::from_bit(b.id.into()).ok_or("unknown style")?;
                if style == Transition && sheets.contains(&(index as u32)) {
                    return Ok(());
                }
                let held = held.contains(&(index as u32));
                if style == TouchAction && (held || grips.contains(&(index as u32))) {
                    let value = exact_core_plan::literal_value(p, &b);
                    if value != Some(exact_plan::Value::str("none"))
                        && value
                            != Some(exact_plan::Value::Number(
                                exact_schema::TouchAction::None as u8 as f64,
                            ))
                    {
                        return Err(match held {
                            true => "On an element with pointer events, Linux reads only `touch-action=\"none\"`. Remove any other value.",
                            false => "Linux drag handles need touch-action none",
                        }
                        .into());
                    }
                    return Ok(());
                }
                if style == Scale && photo_scales.contains(&(index as u32)) {
                    return Ok(());
                }
                if exact_core_plan::selection_binding(p, &b) {
                    return Ok(());
                }
                let gesture = gestured.contains(&(index as u32));
                if gesture && matches!(style, Translate | TranslatePercent | TranslateZ)
                    || MOTION && (!gesture || style == Visibility) && motion::moves(style)
                    || MOTION && motion::names_drag(style)
                {
                    return Ok(());
                }
                if matches!(
                    style,
                    BorderStyleTop | BorderStyleRight | BorderStyleBottom | BorderStyleLeft
                ) {
                    return match plain_border(p, &b) {
                        true => Ok(()),
                        false => Err(BORDER_REPAIR.into()),
                    };
                }
                if style == Cursor {
                    return match desktop_cursor(p, &b) {
                        true => Ok(()),
                        false => Err(CURSOR_REPAIR.into()),
                    };
                }
                if style == CornerShape
                    && exact_core_plan::literal_value(p, &b).is_some_and(|v| {
                        matches!(
                            v.as_str(),
                            Some(
                                "-exact-grouped-card-corner-shape"
                                    | "-exact-grouped-edge-corner-shape"
                            )
                        )
                    })
                {
                    return Ok(());
                }
                if !vocabulary::style(style) {
                    let name = spelling::style(style);
                    let why = app.uniform.then(|| drawn::refusal(style, &name)).flatten();
                    return Err(why.unwrap_or_else(|| {
                        format!("Linux does not support the style {name}. Remove it from the Linux entry.")
                    }));
                }
            }
            BindingKind::Prop => {
                use PropId::*;
                let prop = PropId::from_wire(b.id).ok_or("unknown property")?;
                if prop == InteractiveWidget {
                    if exact_core_plan::literal_value(p, &b)
                        .as_ref()
                        .and_then(|v| v.as_str())
                        != Some("resizes-content")
                    {
                        return Err(
                            "Linux uses the allocated client area for resizes-content".into()
                        );
                    }
                    return Ok(());
                }
                #[cfg(feature = "transfers")]
                if uses_transfers && exact_core_plan::native_tables::transfer_property(prop) {
                    return Ok(());
                }
                if prop == BackgroundMaterial {
                    if exact_core_plan::binding_closed_values(p, &b, |v| {
                        matches!(v.as_str(), Some("glass" | "glass-clear" | "none")).then_some(())
                    })
                    .is_none()
                    {
                        return Err(
                            "Linux materials must resolve to glass, glass-clear or none".into()
                        );
                    }
                    return Ok(());
                }
                if matches!(
                    prop,
                    SmartQuotes | SmartDashes | SmartInsertDelete | TextReplacement
                ) {
                    if exact_core_plan::binding_literal_value(p, &b)
                        != Some(exact_plan::Value::Bool(false))
                    {
                        return Err(format!(
                            "Linux supports only literal false for `{}`",
                            spelling::property(prop)
                        ));
                    }
                    return Ok(());
                }
                #[cfg(feature = "wall-clock")]
                if timed && matches!(prop, Datetime | TimeFormat) {
                    return Ok(());
                }
                if prop == NavigationSplit {
                    return navigation_split(p, &b, panes.contains(&(index as u32)))
                        .map_err(Into::into);
                }
                if linked && matches!(prop, NativeViewModuleName | NativeViewProps) {
                    return Ok(());
                }
                if matches!(
                    prop,
                    Dataset | Hatch | ReorderGroup | ReorderFor | HeightDragFor
                ) {
                    return Ok(());
                }
                if prop == Rel && search_tabs.contains(&(index as u32)) {
                    return Ok(());
                }
                if prop == Target {
                    if apart.contains(&(index as u32)) {
                        return Ok(());
                    }
                    return Err(r#"Linux opens a link with `target="_blank"` or `window` to a page of the app in another window, and one with `target="_blank"` to the web in the person's browser. Start its `href` with / in an app with `routes`, or with https:// for the browser. Otherwise remove `target` or `window`"#.into());
                }
                if !vocabulary::property(prop) && prop.widget_aria().is_none() {
                    if let Some(why) = exact_core_plan::spin_value_refusal(&b, "Linux") {
                        return Err(why);
                    }
                    if let Some(why) = exact_core_plan::swipes::delete_refusal(p, &b, "Linux") {
                        return Err(why);
                    }
                    let name = spelling::property(prop);
                    return Err(format!(
                        "Linux does not support the property `{name}`. Remove it from the Linux entry."
                    ));
                }
                if prop == Command {
                    let mut unsupported = None;
                    let closed = exact_core_plan::closed_string_words(p, &b, |value| {
                        if !matches!(value, "show-modal" | "close" | "request-close") {
                            unsupported = Some(format!("unsupported Linux command {value:?}"));
                        }
                    });
                    if let Some(reason) = unsupported {
                        return Err(reason);
                    }
                    if !closed {
                        return Err(r#"Linux needs to know every value of `command`. Use "show-modal", "close" or "request-close" in each branch."#.into());
                    }
                }
                if matches!(prop, Href | SemanticTag) {
                    let Some(id) = exact_core_plan::direct(p.code(b.expr), exact_plan::Opcode::Str)
                    else {
                        if prop == Href {
                            return Ok(());
                        }
                        return Err(format!(
                            "Linux needs a literal `{}`",
                            spelling::property(prop)
                        ));
                    };
                    let value = p.str(exact_plan::StrId(id));
                    match prop {
                        SemanticTag
                            if app.regions.is_none()
                                && matches!(value, "remote-surface" | "widget-surface") =>
                        {
                            return Err("a remote region requires a declared provider".into())
                        }
                        Href if app.regions.is_some() && web_link(value) => {
                            return Err("private sample profiles have no external links".into())
                        }
                        Href if !(value.starts_with('/') && !value.starts_with("//")
                            || web_link(value)) =>
                        {
                            return Err(
                                "Linux links must name an in-app path or an HTTPS address".into()
                            )
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    };
    for (index, b) in p.bindings.iter().enumerate() {
        let site = AdmissionSite::Binding(exact_plan::BindingsId(index as u32));
        refusals.check(site, admit_binding(index, b));
    }
    refusals.finish()?;
    #[cfg(feature = "providers")]
    if linked {
        return Ok(providers::validate(app, p)?);
    }
    #[cfg(feature = "activities")]
    if activity::present(app) {
        if !DATA
            || app.world.is_some()
            || app.regions.is_some()
            || app.workspace.is_some()
            || !app.vectors.is_empty()
        {
            return Err("use only local controls in an activity app".into());
        }
        #[cfg(feature = "app-code")]
        if let Some(code) = &app.app_code {
            if let Some(missing) = exact_core_plan::app_source_names(p)
                .find(|name| !code.sources.iter().any(|s| s == name))
            {
                return Err(format!(
                    "Linux compiled app code package does not list declared source `{missing}`"
                )
                .into());
            }
        }
        return Ok(());
    }
    #[cfg(feature = "signed-live")]
    if let Some(Payload::Live(contract)) = &app.payload {
        return Ok(contract.check(app, p, DATA)?);
    }
    #[cfg(feature = "facts")]
    if let Some(Payload::Facts(installed)) = &app.payload {
        if !DATA || !presenter.is_facts() {
            return Err("wrong Linux facts presenter".into());
        }
        #[cfg(not(feature = "wall-clock"))]
        let timed = false;
        // A window that reports its focus has a presenter of its own.
        let page = presenter != Provider::Facts;
        return Ok(delivery::standalone(p, installed.as_ref(), timed, page)?);
    }
    #[cfg(feature = "queries")]
    if let Some(Payload::Queries(receipt)) = &app.payload {
        if !DATA {
            return Err("wrong Linux query presenter".into());
        }
        return Ok(live::validate(app, p, receipt)?);
    }
    if !DATA {
        return Ok(());
    }
    #[cfg(feature = "app-code")]
    if app.app_code.is_some() {
        return Ok(app_code::validate(app, p)?);
    }
    #[cfg(feature = "script")]
    match &app.payload {
        Some(Payload::Script(module)) => return Ok(script::validate(app, p, module, &[])?),
        Some(Payload::Documents(binding, module)) => {
            binding.validate(p)?;
            return Ok(script::validate(app, p, module, &binding.sources)?);
        }
        _ => {}
    }
    match &app.binding {
        None if presenter.base() == Provider::Commands
            || app.regions.is_some()
            || app.world.is_some()
            || app.payload.is_some()
            || viewport_only(p, app.surfaces.is_some()) =>
        {
            Ok(())
        }
        None => Ok(network(app, p)?),
        Some(local) => Ok(local.covers(p, window_sources(app, p, presenter)?)?),
    }
}
