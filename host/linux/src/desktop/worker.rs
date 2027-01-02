//! The worker is the sole owner of the app. An input names the visit the user saw.
use super::*;
use crate::{paint, Host, Rect};
use backend::{Backend, Surface};
use exact_engine_api::Engine;
use exact_scene::{flag, state, Authored, Role, Text};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

mod frame;
mod input;
pub(super) mod intersect;
pub(super) mod lines;
mod project;
pub(super) mod sizes;
pub(super) use crate::host::motion_ends::Ended;
#[cfg(feature = "app-code")]
pub(super) use frame::schedule_stream_frame;
pub(super) use frame::Frame;
pub(super) use input::End;
use input::Visits;
pub(super) use input::{
    watch_parent, Action, Around, Found, Interactions, Jump, Port, Receipt, Target,
};
#[cfg(test)]
use project::reserve_list;
use project::{project, stops, Pictures};

#[cfg(feature = "providers")]
impl Control {
    pub fn child_data(&self) -> Result<(&str, &str), String> {
        self.child
            .as_deref()
            .and_then(|data| data.split_once('\0'))
            .ok_or_else(|| "invalid Linux view payload".into())
    }
}

pub(super) struct Control {
    pub palette: paint::Palette,
    pub around: Option<Box<Around>>,
    #[cfg(feature = "providers")]
    child: Option<String>,
    #[cfg(feature = "commands")]
    pub picker: Option<std::sync::Arc<exact_core_engine::forms::Picker>>,
    #[cfg(feature = "commands")]
    pub files: Option<exact_core_engine::forms::FileInput>,
    #[cfg(feature = "commands")]
    pub form: Option<Box<forms::Form>>,
    #[cfg(feature = "commands")]
    pub choices: Option<std::sync::Arc<exact_core_engine::forms::Choices>>,
    #[cfg(feature = "transfers")]
    pub transfer: Option<Box<drag::Site>>,
    #[cfg(feature = "reader")]
    pub document: Option<Box<reader::Packet>>,
    #[cfg(feature = "surfaces")]
    pub drawn: Option<Box<surface::Packet>>,
    #[cfg(feature = "videos")]
    pub video: Option<Box<video::Packet>>,
    #[cfg(feature = "showcase")]
    pub region: Option<Box<regions::Packet>>,
    pub port: Option<Port>,
    pub sticky: Option<scroll::Sticky>,
    /// It stays in place while the window's own content scrolls.
    pub pinned: bool,
    pub material: Option<u32>,
    pub background: Option<exact_scene::Paint>,
    pub row: Option<lines::Row>,
    /// For a presenter that composes every box, and for GTK text areas.
    pub inner: Option<Box<Inner>>,
    /// The width its text was measured with, before it moved to whole pixels.
    #[cfg_attr(not(feature = "wayland-desktop"), allow(dead_code))]
    pub span: f32,
    pub target: Target,
    pub kind: Kind,
    pub rect: Rect,
    pub enabled: bool,
    pub title: String,
    pub runs: Vec<text::Run>,
    /// The lines of a text, as layout placed them.
    #[cfg(feature = "uniform")]
    pub words: String,
    pub name: String,
    /// The text of the elements in `aria-describedby`.
    pub description: String,
    pub meta: exact_core_engine::TerminalNodeMeta,
    pub motion: Option<Box<motion::Motion>>,
    pub hover: Option<Box<native::hover::Hover>>,
    /// What moves inside can leave this box without being cut off.
    pub spills: bool,
    /// Its opacity is below 1 or can change, so its widget draws it and its contents as one.
    pub fades: bool,
    pub menu: Option<Box<layers::Command>>,
    #[cfg(all(feature = "commands", feature = "origin"))]
    pub link: Option<std::sync::Arc<origin::links::Link>>,
    pub handle: Option<Box<height::Handle>>,
    pub role: Role,
    /// The role that the author wrote. A link keeps it for the keys of the grid around it.
    pub written: Role,
    /// The keys that Exact supplies in a toolbar or a grid. A listbox or a tree has `items` too.
    pub keys: Option<exact_core_engine::recovery::GroupKeys>,
    pub items: Option<std::sync::Arc<crate::focus_group::Choices>>,
    pub state: u32,
    pub value: u32,
    pub symbol: Option<&'static str>,
    /// The line runs right to left, so a theme icon that points along it is mirrored.
    pub rtl: bool,
    pub graphic: Option<vector::Graphic>,
    pub photo: Option<raster::Photo>,
    pub multiline: bool,
    pub hidden: bool,
    /// A button with `aria-actions`.
    pub acts: bool,
    /// A link whose page the person can open in another window.
    pub apart: bool,
    pub parent: Option<Target>,
    pub group: bool,
    pub passive: bool,
    /// A text in a button that the app leaves to the pointer. A press on it is the button's.
    pub in_button: bool,
    pub modal: bool,
    #[cfg(feature = "custom-sidebar")]
    pub sidebar: bool,
    pub font: Option<f32>,
    pub ink: Option<u32>,
    pub language: exact_schema::Language,
    pub style: Option<exact_scene::TextStyle>,
}

/// Where a box shows its content, as whole-pixel or authored insets from its
/// top, right, bottom and left edges.
#[derive(Clone, PartialEq, Default)]
pub(super) struct Inner {
    pub parts: inline::Parts,
    /// The border of a box that clips what it contains, or of a field that clips its hint.
    pub clip: Option<[i32; 4]>,
    /// The padding and border around the box's own text.
    pub text: [f32; 4],
}

pub(super) struct Modal {
    pub target: Target,
    pub palette: paint::Palette,
    pub opacity: f32,
    pub motion: Option<Box<motion::Motion>>,
    pub veil: Option<u32>,
    pub material: Option<u32>,
    pub radius: f32,
    pub title: String,
    pub rect: Rect,
    pub alert: bool,
    /// Where the focus can go when the dialog opens, the best first. Only its first frame says.
    pub stops: Option<Vec<Target>>,
    /// What the dialog itself hears.
    pub meta: Box<exact_core_engine::TerminalNodeMeta>,
}

pub(super) enum Background {
    Pixels(Vec<u8>),
    Fills(std::sync::Arc<[paint::Quad]>),
}

mod live;
use live::{limit_fills, next_ground, LiveRegions, ShownGround, MAX_MOVING};

#[cfg(test)]
#[path = "../../tests/desktop/projection.rs"]
pub(super) mod tests;

mod start;
#[cfg(feature = "facts")]
pub(super) use start::work_session;
pub(super) use start::{dimensions, work, Channels, PIXEL_LIMIT};

#[cfg(feature = "signed-live")]
use updates::live::{Control as DeliveryControl, Event as Update, Step};

/// A frame reads the whole page, so pictures that come within so many milliseconds share one, and
/// those that are far from what shows wait longer for others.
const TOGETHER: f64 = 100.;
const FAR: f64 = 1000.;

pub(super) fn drive<const MOTION: bool, B: Backend>(
    mut host: B,
    mut interactions: Interactions,
    catalogue: vector::Catalogue,
    images: impl Into<raster::Opening>,
    symbol_size: f32,
    origin: Instant,
    Channels {
        open_web,
        opening,
        #[cfg(feature = "uniform")]
        scale,
        #[cfg(not(feature = "uniform"))]
            scale: _,
        whole,
        turns: _,
        drain_on_close,
        #[cfg(feature = "event-streams")]
            streams: _,
        settings,
        entry: _,
        mut seen,
        input,
        events,
        frames,
        #[cfg(feature = "commands")]
        commands,
        #[cfg(feature = "commands")]
        mut port,
        #[cfg(feature = "app-code")]
            platform_main: _,
        #[cfg(feature = "sounds")]
        speaker,
    }: Channels,
    #[cfg(feature = "signed-live")] mut update: Option<&mut DeliveryControl<'_, B>>,
) -> Result<(), String> {
    #[cfg(feature = "commands")]
    let ticket = windows::Ticket::for_port(port.as_ref());
    let drain_on_close = drain_on_close || settings.as_ref().is_some_and(|s| s.has_settings());
    let read_only = settings.is_some_and(|s| !s.writable());
    let mut live = LiveRegions::default();
    #[cfg_attr(not(feature = "reader"), allow(unused_mut))]
    let mut images = images.into();
    // A refused account has no plan to read until a retry opens it.
    #[cfg(feature = "reader")]
    let (documents, installed) = (
        Cell::new(std::mem::take(&mut images.inputs.documents)),
        std::cell::OnceCell::new(),
    );
    let mut detailed = None;
    let mut grouped = None;
    let mut keyed = None;
    let symbols = vector::symbols(&images.inputs)?;
    let ends = input.clone();
    let mut cache = raster::Cache::new(images, input);
    #[cfg(feature = "uniform")]
    let mut painter = uniform::Painter::new(&catalogue, &symbols, scale);
    let clock = move || origin.elapsed().as_secs_f64() * 1000.;
    let zero = if MOTION { motion::zero(origin) } else { 0 };
    let mut hours = seen.system.hours;
    #[cfg(feature = "tray")]
    let mut icons = tray::Reader::default();
    let mut serial = 0;
    let mut visits = Visits::default();
    let mut opened = 0;
    visits.rows = exact_core_plan::lists::program::Visit::new(opening);
    let mut session = |host: &mut B,
                       serial: &mut u64,
                       #[cfg(feature = "signed-live")] update: &mut Option<
        &mut DeliveryControl<'_, B>,
    >|
     -> Result<(), String> {
        let mut receipt = Receipt {
            id: *serial,
            ..Default::default()
        };
        #[cfg(feature = "transfers")]
        let mut transfers = drag::Session::default();
        #[cfg(feature = "commands")]
        let mut pickers = input::Pickers::default();
        #[cfg(feature = "commands")]
        cache.revoke(host);
        #[cfg(feature = "tray")]
        icons.retire();
        let mut pending = None;
        let mut shown: ShownGround = None;
        let mut displayed = paint::Palette::default();
        let mut design = None;
        let mut last_positions = None;
        // An account that is still opening has no plan to read, so the first screen reads it.
        let mut nests = None;
        let mut watch = intersect::Watch::default();
        let mut sizes = sizes::Sizes::default();
        let mut around_exits = std::collections::HashSet::new();
        let mut drawn_lines = None;
        #[cfg(feature = "gtk-refresh")]
        let mut pulls = refresh::Pulls::default();
        let mut resume_input = false;
        let mut queued = std::collections::VecDeque::new();
        let mut downs = keydown::Downs::default();
        #[cfg(feature = "reader")]
        let mut asks = Vec::new();
        #[cfg(feature = "sounds")]
        let mut player = sound::player(speaker.clone(), origin);
        #[cfg(feature = "videos")]
        let mut seeks = Vec::new();
        #[cfg(feature = "videos")]
        #[cfg_attr(not(feature = "signed-live"), expect(unused_mut))]
        let mut videos = std::cell::OnceCell::new();
        #[cfg(feature = "videos")]
        let mut fence = video::Fence::default();
        #[cfg(feature = "surfaces")]
        let mut drawn = surface::Told::default();
        let mut edit = 0;
        let mut previous = None;
        let mut activated = false;
        let mut changed = false;
        // When the pictures that came are due at the latest, and when the last frame was.
        let mut pictures = (None::<f64>, 0.);
        let mut moved = intersect::Moved::default();
        // Whether other pictures may be near the view since they were last asked for.
        let mut scrolled = false;
        #[cfg(feature = "commands")]
        let mut epoch = ticket.epoch();
        let mut draining = false;
        let mut flushing = false;
        #[cfg(feature = "app-code")]
        let mut stream_frame_requested = false;
        // A sender that keeps up with the display has its next value ready for the next frame, and
        // asking for that frame when the value comes can miss it.
        #[cfg(feature = "app-code")]
        let mut stream_showed = false;
        #[cfg(feature = "account")]
        let mut screen = account::Screen::Fixed;
        loop {
            #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
            if host.take_reload() {
                let _ = frames.unbounded_send(Ok(Frame {
                    reload: true,
                    ..Default::default()
                }));
                break;
            }
            // A press with no revision must not advance a later background update.
            let activation = std::mem::take(&mut activated);
            #[cfg(feature = "commands")]
            let Some(turn) = ticket.enter()?
            else {
                return Ok(());
            };
            #[cfg(feature = "commands")]
            if let Some(port) = &mut port {
                if epoch != ticket.epoch() {
                    epoch = ticket.epoch();
                    #[cfg(feature = "tray")]
                    icons.retire();
                    queued.clear();
                    pending = None;
                    shown = None;
                    previous = None;
                    edit = 0;
                    changed = true;
                    resume_input = false;
                    live = LiveRegions::default();
                    cache.revoke(host);
                    pickers = input::Pickers::default();
                    host.revoke()?;
                }
                host.report(port);
            }
            #[cfg(feature = "tray")]
            while let asked @ Some(_) = host.take_ask() {
                let _ = frames.unbounded_send(Ok(Frame {
                    asked,
                    ..Default::default()
                }));
            }
            #[cfg(feature = "web-links")]
            host.take_links().into_iter().for_each(&open_web);
            if host.take_close() {
                #[cfg(feature = "commands")]
                if let Some(port) = &mut port {
                    port.leave();
                }
                let _ = frames.unbounded_send(Ok(Frame {
                    closes: true,
                    ..Default::default()
                }));
            }
            let motions = host.take_motions();
            if !motions.is_empty() {
                if MOTION {
                    let _ = frames.unbounded_send(Ok(Frame {
                        motions,
                        ..Default::default()
                    }));
                } else {
                    let revision = host.surface().view.snapshot.header.revision;
                    for (ticket, _) in motions {
                        let _ = ends.send(Action::Moved(Ended {
                            ticket,
                            finished: true,
                            revision,
                        }));
                    }
                }
            }
            host.follow_window(seen.facts())?;
            if hours != seen.system.hours {
                hours = seen.system.hours;
                host.follow_hours(hours)?;
            }
            if let fill @ Some(_) = host.take_screen() {
                let _ = frames.unbounded_send(Ok(Frame {
                    fill,
                    ..Default::default()
                }));
            }
            #[cfg(feature = "account")]
            {
                if screen.expired() {
                    #[cfg(feature = "tray")]
                    icons.retire();
                    // Ends what plays. The next screen numbers its voices from one again.
                    #[cfg(feature = "sounds")]
                    {
                        player = sound::player(speaker.clone(), origin);
                    }
                    // A retired screen may never paint. Its receipts and input cannot
                    // advance another engine, even if the scene starts at the same ids.
                    pending = None;
                    shown = None;
                    watch = Default::default();
                    sizes = Default::default();
                    displayed = paint::Palette::default();
                    design = None;
                    cache.revoke(host);
                    #[cfg(feature = "commands")]
                    {
                        pickers = input::Pickers::default();
                    }
                    // The window keeps its size, so the next screen needs the last one.
                    for action in queued.drain(..) {
                        if matches!(action, Action::Size(..)) {
                            host.input(action)?;
                        }
                    }
                    resume_input = false;
                    previous = None;
                    live = LiveRegions::default();
                    #[cfg(feature = "videos")]
                    {
                        seeks.clear();
                        fence.retire(visits.serial);
                    }
                    let blank = Frame {
                        size: (1, 1),
                        screen: account::Screen::Waiting,
                        ..Default::default()
                    };
                    if frames.unbounded_send(Ok(blank)).is_err() {
                        return Ok(());
                    }
                }
                screen = host.screen();
                if matches!(screen, account::Screen::Waiting) {
                    if draining {
                        break;
                    }
                    match account::wait(&events, &frames, host, clock()) {
                        Action::End => break,
                        action
                        @ (Action::Appearance(_) | Action::Screen(_) | Action::Turned(_)) => {
                            seen.hear(&action)
                        }
                        Action::Image(url, serial, image) => cache.finish(url, serial, image),
                        action @ (Action::Size(..) | Action::Retry(_)) => host.input(action)?,
                        _ => host.settle()?,
                    }
                    continue;
                }
            }
            if MOTION && pending.is_none() && queued.is_empty() {
                host.advance_height(clock())?;
            }
            // What shows is known once the display has the last frame.
            if receipt.id > 0 && pending.is_none() && !host.stale() {
                // As in a browser, an element hears its size before what is in view.
                sizes.report(host, visits.active)?;
                if !host.stale() {
                    watch.report(host, visits.active, seen.page)?;
                }
            }
            if scrolled {
                #[cfg(feature = "commands")]
                let Some(_images) = ticket.enter()?
                else {
                    return Ok(());
                };
                let surface = host.surface();
                let images = surface.media.map_or(&[][..], |media| &media.images);
                moved.look(&mut cache, &surface, images, seen.page, false);
                cache.load(host.provider(), surface.view.snapshot, images);
            }
            scrolled = !queued.is_empty();
            // A busy clock can dirty every frame before its receipt arrives.
            // Give a waiting input one turn before staging the next frame.
            let can_stage = pending.is_none() && !std::mem::take(&mut resume_input);
            #[cfg(feature = "signed-live")]
            let step = if can_stage && queued.is_empty() {
                match update.as_mut() {
                    Some(control) => control(host, Update::Idle)?,
                    None => Step::None,
                }
            } else {
                Step::None
            };
            #[cfg(feature = "signed-live")]
            if step != Step::None {
                changed = true;
                #[cfg(feature = "videos")]
                match step {
                    Step::Freeze => fence.freeze(),
                    Step::Resume => queued.extend(fence.resume()),
                    _ => {}
                }
                if step == Step::Replace {
                    design = None;
                    // An update can bring the first read of the orientation.
                    let now = host.surface().engine.viewport_sample().preferences;
                    seen.turn = now & exact_plan::orientation::SCREEN;
                    #[cfg(feature = "tray")]
                    icons.retire();
                    detailed = None;
                    keyed = None;
                    grouped = None;
                    shown = None;
                    watch = Default::default();
                    sizes = Default::default();
                    #[cfg(feature = "gtk-refresh")]
                    {
                        pulls = Default::default();
                    }
                    previous = None;
                    live = LiveRegions::default();
                    last_positions = None;
                    edit = 0;
                    #[cfg(feature = "videos")]
                    {
                        videos.take();
                        seeks.clear();
                        fence.retire(visits.serial);
                    }
                }
            }
            let engine = host.surface().engine;
            let mut palette = appearance::resolve(engine.app_scheme(), seen.system);
            palette.use_design(engine.plan(), &mut design);
            let due = |at| !cache.loads() || clock() >= at;
            if can_stage && pictures.0.is_some_and(due) {
                changed = true;
            }
            let ground = if can_stage {
                changed |= palette != displayed;
                host.appearance(palette.dark, seen.system.accent)?;
                host.picture(clock())?
            } else {
                None
            };
            #[cfg(feature = "commands")]
            {
                drop(turn);
                if ticket.retired() {
                    return Ok(());
                }
                if ticket.epoch() != epoch {
                    continue;
                }
            }
            #[cfg(feature = "reader")]
            {
                asks.extend(host.take_asks());
                changed |= !asks.is_empty();
            }
            #[cfg(feature = "sounds")]
            if let Some(turn) = host.sounds().take() {
                let (known, lost) = (host.sounds().known, host.sounds().lost.clone());
                player.play(turn, known, host.surface().engine.plan(), &lost);
            }
            #[cfg(feature = "videos")]
            {
                seeks.extend(host.take_seeks());
                changed |= !seeks.is_empty();
            }
            let surface = host.surface();
            let scope = (
                surface.nav.visit,
                surface.nav.panels.clone(),
                surface.view.companion.open_modals.last().cloned(),
                #[cfg(all(feature = "commands", feature = "origin"))]
                surface.collection_modal,
            );
            if previous.as_ref() != Some(&scope) {
                let new_page = previous
                    .as_ref()
                    .is_none_or(|old| old.0 != scope.0 || old.1 != scope.1);
                #[cfg(feature = "transfers")]
                if transfers.leaves(scope.0, scope.2.is_some()) {
                    host.transfer(&mut transfers, drag::Event::Revoke)?;
                    changed = true;
                    continue;
                }
                if new_page {
                    downs.clear();
                }
                visits.change(new_page, scope.2.is_some());
                previous = Some(scope);
            }
            let active = visits.active;
            // A turn can move passive leaves without publishing a new scene.
            let positions = surface.engine.presentation_offsets().map(|(id, _)| id);
            // A reply can change a handler while its old scene waits for paint.
            // Even a reply with identical pixels ends the contact.
            if MOTION && receipt.deliveries != host.deliveries() {
                changed = true;
            }
            #[cfg(feature = "gtk-refresh")]
            pulls.look(&surface, &mut changed);
            #[cfg(feature = "transfers")]
            if can_stage && !changed && ground.is_none() && !host.stale() {
                changed = transfers.lifts_changed(surface.engine);
            }
            // A border that only hides a line changes no box and no paint.
            let read_lines = || {
                let images = surface.media.map_or(&[][..], |m| m.images.as_slice());
                lines::read(&surface, palette, images)
            };
            let mut checked = None;
            if can_stage && !changed && !host.stale() && grouped == Some(lines::Rows::Computed) {
                checked = Some(read_lines());
                changed = checked != drawn_lines;
            }
            if can_stage
                && (ground.is_some() || host.stale() || changed || positions != last_positions)
            {
                last_positions = positions;
                changed = false;
                pictures = (None, clock());
                let scene = surface.view.snapshot;
                let (rows, vectors) = surface
                    .media
                    .map(|m| (m.images.as_slice(), m.drawings.as_slice()))
                    .unwrap_or_default();
                // One item stands for the app, whatever its number of windows.
                #[cfg(all(feature = "tray", feature = "commands"))]
                let first = port.as_ref().is_none_or(windows::Port::first);
                #[cfg(all(feature = "tray", not(feature = "commands")))]
                let first = true;
                #[cfg(feature = "tray")]
                let statuses = if first { host.statuses() } else { &[] };
                #[cfg(feature = "tray")]
                cache.icons(statuses.iter().flat_map(|s| tray::pictures(scene, s)));
                let (photos, sizes) = {
                    #[cfg(feature = "commands")]
                    let _images = if rows.is_empty() {
                        None
                    } else {
                        let Some(turn) = ticket.enter()? else {
                            return Ok(());
                        };
                        Some(turn)
                    };
                    if !cfg!(feature = "uniform") {
                        cache.enlarge(&surface, rows);
                    }
                    moved.look(&mut cache, &surface, rows, seen.page, true);
                    cache.resolve(host.provider(), scene, rows, symbol_size)
                };
                #[cfg(feature = "canvas-trial")]
                let photos = {
                    let mut photos = photos;
                    host.canvases(&mut photos);
                    photos
                };
                let pictured = rows.iter().any(|row| row.kind != 2);
                let mut drawings = {
                    let palettes = palette.each(scene, surface.view.companion);
                    vector::resolve(scene, &catalogue, vectors, palettes)?
                };
                for row in rows.iter().filter(|row| row.kind == 2) {
                    let Some(record) = surface
                        .view
                        .companion
                        .nodes
                        .get(&row.node)
                        .and_then(|m| m.image_source.as_ref())
                        .and_then(|source| symbols.get(source))
                    else {
                        continue;
                    };
                    if let Some(item) = scene.item(row.node) {
                        let size = (
                            item.node.width.round() as i32,
                            item.node.height.round() as i32,
                        );
                        // `currentColor` where nothing sets a colour arrives as zeros.
                        let tint = row.tint.filter(|pair| *pair != [0; 2]).or_else(|| {
                            let palette = |dark| crate::paint::Palette { dark, ..palette };
                            let ink = |dark| palette(dark).tint(None, row.tint_role);
                            Some([ink(false)?, ink(true)?])
                        });
                        drawings.insert(row.node, vector::Graphic::symbol(record, tint, size));
                    }
                }
                let outcomes = cache.outcomes(scene, rows, &drawings, symbol_size);
                #[cfg(feature = "tray")]
                let status = icons.read(
                    statuses,
                    &surface.view,
                    &photos,
                    &drawings,
                    seen.system.dark,
                );
                let mut parts = HashMap::new();
                if MOTION && interactions.reorder {
                    use exact_core_engine::ReorderPart::*;
                    for part in surface.engine.terminal_reorders() {
                        let (List { node, .. } | Row { node, .. } | Handle { node, .. }) = part;
                        parts.insert(node, part);
                    }
                }
                let has_lines = || lines::Rows::of(surface.engine.plan());
                let lines = match *grouped.get_or_insert_with(has_lines) {
                    lines::Rows::None => None,
                    _ => Some(checked.unwrap_or_else(read_lines)),
                };
                let nests = MOTION
                    && *nests.get_or_insert_with(|| {
                        exact_core_plan::visibility::outlasts_hidden(surface.engine.plan())
                    });
                let observed = watch.hears(surface.engine);
                let (has_details, has_actions, has_active, apart) =
                    *detailed.get_or_insert_with(|| {
                        let plan = surface.engine.plan();
                        use exact_core_plan::{access_actions, access_details, active_descendants};
                        let active = active_descendants(plan);
                        let apart = cfg!(feature = "commands") && api::opens_windows(plan);
                        (access_details(plan), access_actions(plan), active, apart)
                    });
                let mut fills = Vec::new();
                let (staged, controls, mut dialog) = project::<MOTION>(
                    &mut fills,
                    &surface,
                    ground,
                    &visits,
                    interactions.routed,
                    &parts,
                    Pictures {
                        previous: receipt.revision,
                        zero,
                        palette,
                        whole,
                        #[cfg(feature = "commands")]
                        panes: port
                            .as_ref()
                            .and_then(|p| p.workspace.as_ref())
                            .map_or(&[], |w| w.layout.panes.as_slice()),
                        #[cfg(feature = "showcase")]
                        registry: host.provider().regions(),
                        #[cfg(feature = "reader")]
                        documents: host.provider().documents().or_else(|| {
                            let read = || {
                                let plan = surface.engine.plan();
                                reader::Documents::installed(plan, documents.take())
                            };
                            installed.get_or_init(read).as_ref()
                        }),
                        lines: lines.as_ref(),
                        observed,
                        nests,
                        acts: has_actions,
                        apart,
                        drawings,
                        photos,
                        #[cfg(feature = "videos")]
                        videos: Some(videos.get_or_init(|| {
                            // An account has no engine to read until its first screen.
                            api::videos::Sources::read(surface.engine.plan())
                        })),
                        images: rows,
                    },
                    #[cfg(feature = "world-trial")]
                    &mut receipt,
                )?;
                if let Some(modal) = dialog.as_mut().filter(|_| opened != active) {
                    modal.stops = Some(stops(&surface, modal.target));
                    opened = active;
                }
                #[cfg(feature = "uniform")]
                let sheets = {
                    let page = (scene, surface.view.companion, surface.nav);
                    let edges = |node: u32| surface.engine.grouped_edges(node);
                    let bits = lines.is_some().then_some(edges);
                    let boxes = (&controls[..], &parts, dialog.as_ref());
                    painter.read(page, boxes, rows, &cache, (palette, bits))
                };
                if grouped == Some(lines::Rows::Computed) {
                    drawn_lines = lines;
                }
                #[cfg(feature = "commands")]
                let controls = pickers.stage(controls, active);
                let mut controls = controls;
                let plan = surface.engine.plan();
                let details = match has_details {
                    true => details::read(&surface, &mut controls),
                    false => Default::default(),
                };
                let actions = match has_actions {
                    true => actions::read(&surface, &controls, dialog.is_some()),
                    false => Default::default(),
                };
                let deferred = match has_active {
                    true => active::read(&surface, &controls, dialog.is_some()),
                    false => Default::default(),
                };
                #[cfg(feature = "transfers")]
                transfers.remember_lifts(&controls);
                let mut lost = Vec::new();
                if MOTION {
                    receipt.deliveries = host.deliveries();
                    let gone = |&(node, generation): &motion::Element| {
                        let item = scene.item(node);
                        item.is_none_or(|item| item.node.generation != generation)
                    };
                    lost.extend(around_exits.extract_if(gone));
                    let motions = controls.iter().filter_map(|c| c.motion.as_ref());
                    around_exits.extend(motions.filter_map(|m| m.around()));
                }
                receipt.id += 1;
                receipt.revision = scene.header.revision;
                *serial = receipt.id;
                #[cfg(feature = "surfaces")]
                if let Some(frame) = drawn.stage(&surface, &controls) {
                    if frames.unbounded_send(Ok(frame)).is_err() {
                        return Ok(());
                    }
                }
                let (background, next) = next_ground(&shown, &staged.frame, &surface, fills);
                #[cfg_attr(not(feature = "commands"), allow(unused_mut))]
                let mut frame = Frame {
                    #[cfg(feature = "origin")]
                    refusal: None,
                    #[cfg(feature = "signed-live")]
                    step,
                    #[cfg(feature = "signed-live")]
                    fonts: None,
                    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                    reload: false,
                    expedite: receipt.id == 1 || activation,
                    watch_focus: shown.is_none()
                        && exact_core_plan::focus_looks(surface.engine.plan()),
                    watch_keys: shown.is_none().then(|| api::keydown(plan)),
                    observed: observed || surface.engine.reads_places(),
                    pictured,
                    #[cfg(feature = "commands")]
                    epoch,
                    #[cfg(feature = "commands")]
                    ranges: None,
                    #[cfg(feature = "commands")]
                    unshown: Vec::new(),
                    #[cfg(feature = "tray")]
                    status,
                    #[cfg(feature = "tray")]
                    asked: None,
                    motions: Vec::new(),
                    closes: false,
                    #[cfg(feature = "app-code")]
                    stream_frame: false,
                    fill: None,
                    #[cfg(feature = "account")]
                    screen: screen.clone(),
                    #[cfg(feature = "commands")]
                    commands: if commands {
                        commands::Bindings::read(&surface, active)
                    } else {
                        Default::default()
                    },
                    #[cfg(feature = "reader")]
                    asks: std::mem::take(&mut asks),
                    #[cfg(feature = "videos")]
                    seeks: std::mem::take(&mut seeks),
                    #[cfg(feature = "surfaces")]
                    drawn: Vec::new(),
                    order: places::reading(scene, &layers::panels(&surface)),
                    parts,
                    folded: disclosure::folded(scene),
                    lost,
                    details,
                    actions,
                    active: deferred,
                    url: surface.engine.url(),
                    visits: [visits.page, active],
                    title: if read_only {
                        Some("Settings won’t be saved in this window".into())
                    } else {
                        surface.title()
                    },
                    live: live.changes(&controls),
                    lifted: match MOTION {
                        true => motion::Lifted::read(&surface, active),
                        false => Vec::new(),
                    },
                    layers: layers::Stack::read(&surface, active),
                    background,
                    #[cfg(feature = "uniform")]
                    sheets,
                    size: surface.view.size,
                    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                    projections: host.projections(&controls)?,
                    controls,
                    #[cfg(feature = "custom-sidebar")]
                    has_sidebar: surface.view.companion.custom_sidebar().is_some(),
                    groups: *keyed.get_or_insert_with(|| exact_core_plan::key_groups(plan)),
                    back: (dialog.is_some() || surface.nav.back).then_some(active),
                    dialog,
                    palette,
                    pin: appearance::pinned(surface.engine.app_scheme()),
                    edit,
                    receipt,
                    blur: host.blur(),
                    aim: host.aim(),
                    #[cfg(feature = "commands")]
                    unselect: host.take_unselect(),
                    #[cfg(feature = "providers")]
                    view_commands: host.view_commands(),
                };
                #[cfg(feature = "commands")]
                {
                    let (surface, aim) = (host.surface(), &mut frame.aim);
                    frame.unshown = pickers.follow_unshown(&surface, active, aim, &frame.controls);
                }
                if frames.unbounded_send(Ok(frame)).is_err() {
                    return Ok(());
                }
                host.hold();
                pending = Some((staged, sizes, outcomes, palette, next));
            }
            #[cfg(feature = "surfaces")]
            if let Some(frame) = drawn.turn(host, palette, !can_stage && pending.is_some()) {
                if frames.unbounded_send(Ok(frame)).is_err() {
                    return Ok(());
                }
            }
            #[cfg(feature = "app-code")]
            if (stream_showed || host.has_pending_latest_streams()) && !stream_frame_requested {
                stream_frame_requested = true;
                if frames
                    .unbounded_send(Ok(Frame {
                        stream_frame: true,
                        ..Default::default()
                    }))
                    .is_err()
                {
                    return Ok(());
                }
            }
            let ready = if draining || flushing || pending.is_none() {
                queued.pop_front()
            } else {
                None
            };
            if ready.is_none() {
                flushing = false;
            }
            let action = if let Some(action) = ready.or_else(|| interactions.first.take()) {
                action
            } else if draining {
                break;
            } else if let Some(deadline) = {
                let shows = pictures.0.filter(|_| pending.is_none());
                host.deadline().into_iter().chain(shows).reduce(f64::min)
            } {
                match events.recv_timeout(Duration::from_secs_f64(
                    ((deadline - clock()) / 1000.).max(0.),
                )) {
                    Ok(a) => a,
                    Err(RecvTimeoutError::Timeout) => {
                        #[cfg(feature = "commands")]
                        let Some(_turn) = ticket.enter()?
                        else {
                            return Ok(());
                        };
                        host.wake(clock())?;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                events.recv().unwrap_or(Action::End)
            };
            #[cfg(feature = "commands")]
            let Some(_turn) = ticket.enter()?
            else {
                return Ok(());
            };
            if let Some(far) = moved.hear(&action, host.surface().view.size) {
                scrolled |= far;
                pictures.0 = pictures.0.map(|due| due.min(pictures.1 + TOGETHER));
            }
            // The worker must not wait on the frame clock. Hold only inputs that
            // might refer to the incoming frame until the display confirms it.
            match action {
                #[cfg(feature = "signed-live")]
                Action::Live(event) => {
                    let Some(control) = update.as_mut() else {
                        continue;
                    };
                    match event {
                        Update::Failed(id) if id == receipt.id && pending.is_some() => {
                            control(host, event)?;
                            pending = None;
                            shown = None;
                            queued.clear();
                        }
                        Update::Painted(_, id, _) if id == receipt.id && pending.is_some() => {
                            control(host, event)?;
                        }
                        #[cfg(feature = "signed-network")]
                        Update::Download(_) => {
                            control(host, event)?;
                        }
                        Update::Stable(..) => {
                            control(host, event)?;
                        }
                        _ => {}
                    }
                    continue;
                }
                // No more frames are guaranteed. Finish earlier user actions in order,
                // still checking each against the displayed and mounted controls.
                Action::End if drain_on_close && !queued.is_empty() => {
                    draining = true;
                    continue;
                }
                #[cfg(feature = "activities")]
                Action::Activity(_) => {
                    host.input(action)?;
                    continue;
                }
                #[cfg(feature = "surfaces")]
                Action::Drawn(_) => {
                    host.input(action)?;
                    continue;
                }
                #[cfg(all(feature = "videos", feature = "account"))]
                Action::Played(_) if screen.expired() => continue,
                #[cfg(feature = "videos")]
                Action::Played(event) => {
                    if let Some(action) = fence.pass(event) {
                        host.input(action)?;
                    }
                    continue;
                }
                #[cfg(feature = "notifications")]
                Action::Reminder(_) => {
                    host.input(action)?;
                    continue;
                }
                // A motion of an account that is leaving answers nobody.
                #[cfg(feature = "account")]
                Action::Moved(_) if screen.expired() => continue,
                // It names the revision that it saw, so it need not wait for the next frame.
                Action::Moved(_) => {
                    host.input(action)?;
                    continue;
                }
                Action::End => {
                    #[cfg(feature = "transfers")]
                    if transfers.active() {
                        host.transfer(&mut transfers, drag::Event::Close)?;
                    }
                    break;
                }
                #[cfg(feature = "commands")]
                Action::Open(issuing, _) if issuing != epoch => continue,
                #[cfg(any(feature = "commands", feature = "app-code-life"))]
                Action::Active(_) => {
                    host.input(action)?;
                    continue;
                }
                #[cfg(feature = "commands")]
                Action::Open(at, ref url) => {
                    if port.as_ref().is_none_or(|port| port.take(at, url)) {
                        host.input(action)?;
                    }
                    continue;
                }
                #[cfg(feature = "tray")]
                Action::Status(issued, ..) if issued != icons.era() => continue,
                #[cfg(all(feature = "tray", feature = "account"))]
                Action::Status(..) if screen.expired() => continue,
                #[cfg(feature = "tray")]
                Action::Status(..) | Action::Kept(..) => {
                    host.input(action)?;
                    continue;
                }
                Action::Wake => {
                    host.settle()?;
                    #[cfg(feature = "reader")]
                    {
                        changed |= installed.get().is_some_and(Option::is_some)
                            || host.provider().documents().is_some();
                    }
                    #[cfg(feature = "transfers")]
                    {
                        changed |= transfers.active();
                    }
                    // A resource handle can change without a layout or text change.
                    #[cfg(feature = "showcase")]
                    {
                        changed |= host.provider().regions().is_some();
                    }
                    continue;
                }
                #[cfg(feature = "app-code")]
                Action::StreamFrame => {
                    stream_frame_requested = false;
                    stream_showed = host.has_pending_latest_streams();
                    host.flush_latest_streams()?;
                    continue;
                }
                action @ (Action::Appearance(_)
                | Action::Screen(_)
                | Action::Turned(_)
                | Action::Page(_)) => {
                    seen.hear(&action);
                    continue;
                }
                Action::Layers(layers) => {
                    host.show_layers(layers);
                    continue;
                }
                Action::Presented(id) => {
                    if id == receipt.id {
                        if let Some((staged, sizes, outcomes, palette, next)) = pending.take() {
                            host.present(staged, &sizes)?;
                            displayed = palette;
                            if next.is_some() {
                                shown = next;
                            }
                            resume_input = !queued.is_empty();
                            if !outcomes.is_empty() {
                                host.image_results(outcomes)?;
                            }
                        }
                    }
                    continue;
                }
                Action::Scrolled(..) => continue,
                Action::Image(url, serial, image) => {
                    let soon = pictures.1 + TOGETHER;
                    if pictures.0.is_none_or(|due| due > soon) {
                        let near = cache.nears(&url);
                        pictures.0 = Some(if near { soon } else { pictures.1 + FAR });
                    }
                    moved.catch_up(&mut cache, &host.surface(), seen.page);
                    cache.finish(url, serial, image);
                    let surface = host.surface();
                    if let Some(media) = surface.media {
                        cache.load(host.provider(), surface.view.snapshot, &media.images);
                    }
                    continue;
                }
                _ if pending.is_some() && !draining && !flushing => {
                    // Focus loss and hide can suspend painting indefinitely.
                    // Process the earlier actions against the last displayed view.
                    if matches!(&action, Action::RequestClose | Action::KeysLeft(_)) {
                        flushing = true;
                    }
                    #[cfg(feature = "world-trial")]
                    if matches!(&action, Action::Canvas(event) if event.boundary()) {
                        flushing = true;
                    }
                    // A burst of motion before the next paint has one final offset.
                    // Preserve ordering across distinct ports, edits and activations.
                    match (queued.back_mut(), &action) {
                        (Some(Action::Scroll(a, value)), Action::Scroll(b, next)) if a == b => {
                            *value = *next;
                        }
                        (Some(Action::Height(a, prev)), Action::Height(b, next))
                            if a == b && prev.follows(next) =>
                        {
                            prev.input = next.input;
                        }
                        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                        (Some(Action::CanvasSize(old)), Action::CanvasSize(next)) => *old = *next,
                        #[cfg(feature = "commands")]
                        (Some(Action::Contact(a, prev)), Action::Contact(b, next))
                            if a == b && prev.joins(next) =>
                        {
                            let [x, y] = prev.moved;
                            **prev = **next;
                            prev.moved[0] += x;
                            prev.moved[1] += y;
                        }
                        #[cfg(feature = "commands")]
                        (Some(Action::Select(a, _)), Action::Select(b, _)) if a == b => {
                            *queued.back_mut().unwrap() = action;
                        }
                        (Some(Action::Size(w, h)), Action::Size(x, y)) => {
                            (*w, *h) = (*x, *y);
                        }
                        #[cfg(feature = "custom-sidebar")]
                        (Some(Action::Sidebar(prev)), Action::Sidebar(next)) => {
                            *prev = *next;
                        }
                        _ => queued.push_back(action),
                    }
                    continue;
                }
                _ => {}
            }
            if matches!(action, Action::RequestClose) {
                host.input(action)?;
                changed = true;
                continue;
            }
            if let Action::KeyUp(stroke) = action {
                if let Some(release) = downs.release(stroke) {
                    host.input(Action::Release(release))?;
                }
                continue;
            }
            if let Action::KeysLeft(locks) = action {
                if let Some(release) = downs.leave(locks) {
                    // This release can itself stage a frame that will never paint.
                    flushing = true;
                    queued.push_front(action);
                    host.input(Action::Release(release))?;
                }
                continue;
            }
            let surface = host.surface();
            let action = visits.validate(surface.engine, action);
            #[cfg(feature = "commands")]
            if let Action::Command(target, key) = &action {
                if commands
                    && commands::Bindings::read(&surface, active).owns(*target, key.as_ref())
                {
                    host.input(Action::Press(*target))?;
                    activated = true;
                }
                continue;
            }
            #[cfg(feature = "reader")]
            if let Action::Approve(grant, answer) = action {
                let _ = answer.send(grant.current(&surface, active));
                continue;
            }
            let live = |t: Target| {
                surface.view.snapshot.item(t.node).is_some_and(|i| {
                    t.visit == active && i.node.generation == t.generation && !surface.inert(t.node)
                })
            };
            #[cfg(feature = "transfers")]
            if let Action::Transfer(event) = action {
                if event.current(receipt.id, live) {
                    changed |= !event.previews();
                    cache.transfer(*event, &mut transfers, port.as_ref(), host)?;
                }
                continue;
            }
            let enabled = |t: Target| {
                let node = surface.view.snapshot.item(t.node)?.node;
                (live(t) && node.flags & flag::DISABLED == 0).then_some(node)
            };
            let shown = |t: Target| {
                let node = enabled(t)?;
                if !surface.presented?.controls.iter().any(|c| c.node == t.node) {
                    return None;
                }
                Kind::of(node.kind)
            };
            #[cfg(feature = "commands")]
            if let Action::Files(job) = action {
                let unshown = live(job.target) && pickers.unshown(&surface, job.target);
                if (unshown || shown(job.target) == Some(Kind::File))
                    && pickers.current(job.target, &job.field)
                    && surface.engine.picker(job.target.node).as_ref() == Some(&job.field)
                {
                    changed |= cache.import(*job, port.as_ref(), host)?;
                }
                continue;
            }
            // An element that is disabled or covered by now still hears the end of a press or a
            // hover. A dialog has a later visit than its page.
            let ends = |t: Target| {
                let item = surface.view.snapshot.item(t.node);
                t.visit >= visits.page && item.is_some_and(|i| i.node.generation == t.generation)
            };
            match &action {
                #[cfg(feature = "world-trial")]
                Action::Canvas(event) if event.current(receipt.canvas) => {}
                #[cfg(feature = "reader")]
                Action::Measured(value) if value.grant.current(&surface, active) => {}
                #[cfg(feature = "reader")]
                Action::Message(value) if value.current(&surface, active) => {}
                #[cfg(feature = "providers")]
                Action::Child(t, message)
                    if message.active()
                        && live(*t)
                        && surface.view.snapshot.item(t.node).is_some_and(|i| {
                            i.node.flags & flag::DISABLED == 0
                                && Kind::of(i.node.kind) == Some(Kind::NativeView)
                        }) => {}
                #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                Action::CanvasSize(_) => {}
                Action::Size(w, h) if dimensions(*w, *h)? != host.window_size() => {}
                #[cfg(feature = "custom-sidebar")]
                Action::Sidebar(_) => {}
                Action::Jump(j) if j.key.is_some() && live(j.owner) => {}
                Action::Window(t, positions) if live(*t) => {
                    for position in *positions {
                        host.input(Action::Scroll(*t, position))?;
                    }
                    continue;
                }
                Action::Scroll(t, _)
                | Action::Hover(t, ..)
                | Action::Reach(t, ..)
                | Action::Enter(t, _)
                    if live(*t) => {}
                Action::Hover(t, None, _) if ends(*t) => {}
                #[cfg(feature = "context-menus")]
                Action::Context(t, ..) if live(*t) => {}
                Action::Hint(opener) if opener.is_none_or(live) => {}
                Action::Height(t, _) if MOTION && live(*t) => {}
                // The frame of a pan can come before the release of its photo, but no reply can.
                Action::Gesture(t, deliveries, _)
                    if MOTION && live(*t) && *deliveries == host.deliveries() =>
                {
                    changed = true;
                }
                Action::Dismiss(v, serial, depth)
                    if *v == active
                        && surface
                            .view
                            .menus
                            .is_some_and(|m| m.serial == *serial && *depth < m.stack.len()) => {}
                Action::Menu(t, binding, _)
                    if matches!(shown(*t), Some(Kind::Button | Kind::Pressable))
                        && layers::Command::read(&surface, t.node).as_ref() == Some(binding) => {}
                Action::Back(v) if active == *v => {}
                Action::Key(visit, focus, key, _)
                    if *visit == active
                        && focus.is_none_or(|(node, generation)| {
                            live(Target {
                                visit: *visit,
                                node,
                                generation,
                            }) && crate::host::displayed(surface.view.snapshot, node)
                                && surface
                                    .view
                                    .snapshot
                                    .item(node)
                                    .is_some_and(|i| i.node.flags & flag::DISABLED == 0)
                        }) =>
                {
                    let companion = surface.view.companion;
                    let dialog = match focus {
                        // The field can become secure while GTK waits for a frame.
                        Some((id, _)) if companion.node(*id).is_some_and(|m| m.secure) => {
                            if let Action::Key(.., answer) = action {
                                let _ = answer.send(keydown::Answer::Goes);
                            }
                            continue;
                        }
                        Some(_) => None,
                        None => paint::open_dialogs(companion).last().and_then(|id| {
                            let item = surface.view.snapshot.item(id)?;
                            Some((id, item.node.generation))
                        }),
                    };
                    if let Some(release) = downs.press(*focus, dialog, key) {
                        // The release can change the page. Check the repeat again after it.
                        queued.push_front(action);
                        host.input(Action::Release(release))?;
                        continue;
                    }
                }
                #[cfg(all(feature = "commands", feature = "origin"))]
                Action::Link(t, _)
                    if surface.collection_modal.is_some()
                        && matches!(shown(*t), Some(Kind::Button | Kind::Pressable)) =>
                {
                    host.input(action)?;
                    activated = true;
                    continue;
                }
                Action::Press(t) | Action::Click(t, ..)
                    if input::takes_press(&surface, *t, shown(*t)) =>
                {
                    if input::intercept_press(&surface, *t, host, &open_web) {
                        continue;
                    }
                }
                #[cfg(feature = "commands")]
                Action::Apart(t) if input::takes_press(&surface, *t, shown(*t)) => {}
                Action::Choice(t, ..) if live(*t) => changed = true,
                Action::Spin(t, to) if live(*t) => {
                    input::spin(host, *t, *to)?;
                    continue;
                }
                #[cfg(feature = "commands")]
                Action::Check(t, _) if shown(*t) == Some(Kind::Checkbox) => {
                    changed = true;
                    let meta = surface.view.companion.nodes.get(&t.node);
                    if !meta.is_some_and(|m| m.has_press) {
                        use exact_core_engine::forms::ControlEdit;
                        host.input(Action::Control(*t, ControlEdit::Toggle))?;
                        continue;
                    }
                }
                #[cfg(feature = "commands")]
                Action::Control(t, edit)
                    if matches!(shown(*t), Some(Kind::Checkbox | Kind::Switch | Kind::Range)) =>
                {
                    // An intermediate range sample with no input handler has
                    // no revision. Restaging the old value would move the thumb.
                    use exact_core_engine::forms::ControlEdit::Adjust;
                    changed |= !matches!(edit, Adjust { commit: false, .. });
                }
                #[cfg(feature = "commands")]
                Action::Contact(t, contact)
                    if contact.edge.reaches_all() && ends(*t)
                        || live(*t)
                            && (surface.view.snapshot.item(t.node))
                                .is_some_and(|i| i.node.flags & flag::DISABLED == 0) => {}
                #[cfg(feature = "commands")]
                Action::Select(t, _) if live(*t) => {}
                #[cfg(feature = "commands")]
                Action::Pick(t, picker, text) => {
                    changed = true;
                    if shown(*t) != Some(picker.kind)
                        || !pickers.take(*t, picker, text, surface.engine)
                    {
                        continue;
                    }
                }
                #[cfg(feature = "commands")]
                Action::Selected(..) => {}
                #[cfg(feature = "commands")]
                Action::Formats(t, _) if shown(*t) == Some(Kind::Field) => {}
                #[cfg(feature = "commands")]
                Action::Choose(t, frame, _) => {
                    changed = true;
                    if *frame != receipt.id || shown(*t) != Some(Kind::Select) {
                        continue;
                    }
                }
                #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                Action::FieldKey(t, ..) if shown(*t) == Some(Kind::Field) => {}
                #[cfg(feature = "gtk-refresh")]
                Action::Refresh(t) if enabled(*t).is_some() => {}
                Action::RefreshField(t) if live(*t) => {
                    changed = true;
                    continue;
                }
                Action::Editor(t, _, true, _) | Action::Submit(t, _)
                    if shown(*t) == Some(Kind::Field) => {}
                #[cfg(feature = "origin")]
                Action::Editor(t, n, false, _) if shown(*t) == Some(Kind::Field) => {
                    if let Some(value) = host.take_change(*t, *n) {
                        // A change can retire the field. Check the blur against its result.
                        host.input(Action::Change(*t, value))?;
                        queued.push_front(action);
                        continue;
                    }
                }
                Action::Editor(t, _, false, _) if live(*t) => {}
                Action::Edit(t, n, _) if t.visit == active || t.visit == visits.page => {
                    // A field may have become disabled or covered since GTK sent the edit.
                    edit = *n;
                    changed = true;
                    if shown(*t) != Some(Kind::Field) {
                        continue;
                    }
                }
                _ => continue,
            }
            #[cfg(feature = "reader")]
            {
                changed |= installed.get().is_some_and(Option::is_some)
                    || host.provider().documents().is_some();
            }
            activated = action.activates();
            host.input(action)?;
        }
        host.close()
    };
    let result = loop {
        let result = session(
            &mut host,
            &mut serial,
            #[cfg(feature = "signed-live")]
            &mut update,
        );
        #[cfg(feature = "signed-live")]
        if result.is_err()
            && update
                .as_mut()
                .is_some_and(|control| control(&mut host, Update::Failed(serial)).is_ok())
        {
            continue;
        }
        break result;
    };
    let finish = host.finish(
        &events,
        #[cfg(feature = "commands")]
        &ticket,
    );
    result.and(finish)
}
