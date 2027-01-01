//! The writer owns the directory. Only the worker drives the collection engine.
use super::*;
use crate::{
    host::{
        reveal::{self, Align},
        viewport, Aimed, WindowFacts,
    },
    navigation::Navigation,
    paint::View,
    Painted,
};
use backend::{Backend, Surface};
use exact_collection_door::{CollectionReply, CollectionWork, Collections};
#[cfg(feature = "context-menus")]
use exact_core_engine::terminal_menus::Binding;
use exact_core_engine::TerminalCompanion;
use exact_engine_api::{
    Acknowledgement, Engine, Event, FieldAction, ScrollMotion, ShownIdentity, ShownInputs, Verdict,
};
use exact_engine_origin::{Collecting, CollectionCapability, CollectionLinks, Origin};
use exact_origin_start::{CloseProgress, Collection, ProductLinks, Progress, Started};
use exact_origin_state::{
    time::{launching_with, WallPoll},
    Draws,
};
use exact_partition_writer::ProjectedOrigin;
use exact_plan::Value;
use exact_scene::Snapshot;
use exact_store_file_host::{collection_partition, NativeDirectory};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

#[cfg(feature = "commands")]
pub(super) mod links;
mod local;
#[cfg(feature = "popover-commands")]
mod popovers;
#[cfg(feature = "collection-windows")]
pub(super) mod several;
pub(super) mod startup;
pub(super) use local::open_collecting;
use local::Local;

/// The program of a collection beside compiled code calls this, whatever else the build links.
#[cfg(feature = "app-code")]
const _: fn(bool) -> Result<(), String> = super::app_code::run_origin::<false, false>;

impl Options {
    pub(super) fn collection(
        _id: &str,
        _commands: bool,
        _plan: &exact_plan::Plan,
        dev: bool,
    ) -> Self {
        Self {
            dev,
            collection: Some(opening::Collection::Device),
            drain_on_close: true,
            #[cfg(feature = "commands")]
            commands: _commands.then(|| commands::Policy::read(_plan)),
            #[cfg(feature = "commands")]
            slider: exact_core_plan::needs_slider(_plan),
            #[cfg(feature = "tray")]
            tray: tray::Spec::read(_id, _plan),
            ..Default::default()
        }
    }
}

/// `MOTION` is for a collection whose boxes move.
pub fn run_product<const MOTION: bool>(commands: bool) -> Result<(), String> {
    let provider = match MOTION {
        true => api::MotionWindow::Origin.presenter(true),
        false => api::Provider::origin(commands && cfg!(feature = "commands")),
    };
    run_presenter::<MOTION>(
        provider,
        commands,
        |bytes| decode(bytes, provider),
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        |_| None,
    )
}

#[cfg(feature = "script")]
pub fn run_script_product<S: crate::worker::Requests + Default>() -> Result<(), String> {
    let provider = match S::HTTP {
        true => api::Provider::OriginScriptHttp,
        false => api::Provider::OriginScript,
    };
    let read = |bytes: &[u8]| match S::HTTP {
        true => admitted(api::origin::decode_sending(bytes)?, provider),
        false => decode(bytes, provider),
    };
    run_presenter::<false>(provider, true, read, script::connect::<S>)
}

pub(super) fn run_presenter<const MOTION: bool>(
    provider: api::Provider,
    commands: bool,
    read: impl Fn(&[u8]) -> Result<Opened, String> + Sync,
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    connect: impl FnOnce(&mut api::App) -> Option<script::Connections>,
) -> Result<(), String> {
    let Some((bundle, dev, entry)) = package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    #[cfg_attr(
        not(any(feature = "script", feature = "providers", feature = "app-code")),
        allow(unused_mut)
    )]
    let (mut app, plan) = bundle.decode(read)?;
    // `package_for` leaves a package with a client to this check.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    entry.admit(plan.plan())?;
    if dev && !app.dev {
        return Err("wrong Linux host or launch mode".into());
    }
    let Some(entry) = entry.first(plan.plan(), dev)? else {
        return Ok(());
    };
    let catalogue = vector::decode(&app)?;
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    let calls = connect(&mut app);
    #[cfg(feature = "collection-windows")]
    if api::opens_windows(plan.plan()) {
        return several::run::<MOTION>(
            data_dir(&app)?,
            app,
            plan.plan(),
            catalogue,
            entry,
            dev,
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            |_, _| calls.as_ref().map(|open| open.again()),
        );
    }
    let mut options = Options::collection(&app.id, commands, plan.plan(), dev);
    #[cfg(feature = "wayland-desktop")]
    if !commands && provider == api::Provider::Origin && direct::forced() {
        options.prepare_direct(plan.plan(), &app.id);
    }
    options.entry = entry;
    options.hint_delays = app.hint_delays;
    if MOTION {
        options.play(plan.plan());
    }
    #[cfg(feature = "surfaces")]
    {
        options.surfaces = surface::App::new(&app);
    }
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    let calls = calls.map(|open| open as script::Connect);
    window(app.name.clone(), options, move |font, channels| {
        run::<MOTION>(
            data_dir(&app)?,
            app,
            plan,
            catalogue,
            font,
            channels,
            dev,
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            calls,
        )
    })
}

type Opened = (api::App, exact_plan::collection::CollectionPlan);

pub(super) fn decode(bytes: &[u8], provider: api::Provider) -> Result<Opened, String> {
    let opened = match provider {
        #[cfg(feature = "script")]
        api::Provider::OriginScript => api::origin::decode_script(bytes)?,
        api::Provider::MotionWindow(_) => api::origin::decode_moving(bytes)?,
        _ => api::origin::decode(bytes)?,
    };
    admitted(opened, provider)
}

fn admitted((app, plan): Opened, provider: api::Provider) -> Result<Opened, String> {
    if app.provider(plan.plan()) != provider {
        return Err("wrong Linux collection presenter".into());
    }
    Ok((app, plan))
}

const LIMIT: Duration = Duration::from_secs(10);

pub(super) fn draw() -> [u8; 16] {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("system randomness for a new collection key");
    bytes
}

pub(super) fn clock(engine: &mut Collecting, start: Instant) -> Result<bool, String> {
    let elapsed = move || start.elapsed().as_secs_f64() * 1000.;
    if engine.live_clock(Box::new(elapsed)) != Verdict::Accepted {
        return Err("collection clock refused".into());
    }
    let plan = engine.engine().plan();
    Ok(exact_origin_state::time::reads_wall_clock(plan) || api::origin::has_datetime(plan))
}

/// No controls are mounted yet. The desktop can report preferences before the first size.
pub(super) fn first_size(
    events: &Receiver<Action>,
    mut hear: impl FnMut(&Action),
) -> Result<Option<(u32, u32)>, String> {
    loop {
        match events.recv() {
            Ok(Action::Size(w, h)) => return worker::dimensions(w, h).map(Some),
            Ok(Action::End) | Err(_) => return Ok(None),
            Ok(action) => hear(&action),
        }
    }
}

pub(super) fn run<const MOTION: bool>(
    directory: std::path::PathBuf,
    app: api::App,
    envelope: exact_plan::collection::CollectionPlan,
    catalogue: vector::Catalogue,
    font: text::Font,
    mut channels: worker::Channels,
    dev: bool,
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))] calls: Option<
        script::Connect,
    >,
) -> Result<(), String> {
    let Some(size) = first_size(&channels.events, |action| channels.seen.hear(action))? else {
        return Ok(());
    };
    channels.follow_turns(envelope.plan());
    let symbol = font.row;
    let path = directory.join("Origin");
    let mut startup = startup::Startup::new(&channels, size);
    let Some(session) = startup.connect(&app, envelope, path, font, dev)? else {
        return Ok(());
    };
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    let calls = calls
        .map(|open| open(session.engine.0.engine().plan(), channels.input.clone()))
        .transpose()?;
    let size = startup.size;
    channels.seen = startup.seen;
    // This build has one kind of window, whichever thread has its store.
    #[cfg(feature = "collection-windows")]
    let session = session.with_door(several::Way::Writer);
    serve::<MOTION, _>(
        session,
        size,
        catalogue,
        app.images,
        symbol,
        channels,
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        calls,
    )
}

/// Open the app over its started store and show it until the window closes.
fn serve<const MOTION: bool, D: Store>(
    mut session: Started<Local, D>,
    size: (u32, u32),
    catalogue: vector::Catalogue,
    images: api::Images,
    symbol: f32,
    mut channels: worker::Channels,
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))] calls: Option<
        script::CollectionCalls<exact_engine_origin::Capability>,
    >,
) -> Result<(), String> {
    let wall = WallPoll::start(wall::read)?;
    let zero = wall.origin;
    let timed = startup::Startup::new(&channels, size).open(&mut session.engine.0, &wall)?;
    let mut host = Device {
        wall: timed.then_some(wall),
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        calls,
        session,
        input: channels.input.clone(),
        size,
        view: Display::showing(!catalogue.is_empty() || !images.empty()),
    };
    host.settle()?;
    // A sibling can send this window to another page before it shows one.
    #[cfg(feature = "collection-windows")]
    let mut asked = None;
    // The engine refuses a write until its first read is answered, so no control shows before.
    while host.awaits_records() {
        let action = channels.events.recv().unwrap_or(Action::End);
        if matches!(action, Action::End) {
            return host.finish(
                &channels.events,
                #[cfg(feature = "commands")]
                &windows::Ticket::for_port(channels.port.as_ref()),
            );
        }
        channels.seen.hear(&action);
        #[cfg(feature = "collection-windows")]
        if matches!(action, Action::Open(..)) {
            asked = Some(action);
            continue;
        }
        host.input(action)?;
    }
    #[cfg(feature = "collection-windows")]
    if let Some(action) = asked {
        host.input(action)?;
    }
    host.follow_hours(channels.seen.system.hours)?;
    worker::drive::<MOTION, _>(
        host,
        Default::default(),
        catalogue,
        images,
        symbol,
        zero,
        channels,
        #[cfg(feature = "signed-live")]
        None,
    )
}

struct Edit {
    target: Target,
    initial: Option<String>,
    changed: Option<String>,
}

/// What to show once the action of the same input has run.
#[cfg(feature = "context-menus")]
struct Asked {
    /// The menu to open or close.
    menu: Option<Binding>,
    /// The node that has the action, and the first turn that can run it.
    action: Option<(u32, u64)>,
    /// The text under the pointer, if no menu is named for it. It hears whether it can open a
    /// menu of its own.
    text: Option<(u32, futures_channel::oneshot::Sender<bool>)>,
}

#[derive(Default)]
pub(super) struct Display {
    identity: Option<ShownIdentity>,
    #[cfg(feature = "commands")]
    modal_serial: u64,
    #[cfg(feature = "commands")]
    launches: links::Launches,
    pub(super) aim: Vec<(u32, Aimed)>,
    focus_serial: u64,
    editor: Option<Edit>,
    scene: Snapshot,
    media: Option<Box<crate::host::Media>>,
    companion: TerminalCompanion,
    nav: Navigation,
    menus: exact_core_engine::terminal_menus::Menus,
    #[cfg(feature = "context-menus")]
    asked: Option<Asked>,
    #[cfg(feature = "popover-commands")]
    popovers: popovers::Popovers,
    /// `None` when the plan places no status item.
    #[cfg(feature = "tray")]
    placed: Option<crate::host::status::Placed>,
    #[cfg(feature = "tray")]
    pub(super) asks: std::collections::VecDeque<tray::Ask>,
    pub(super) fill: Option<bool>,
    pub(super) closes: bool,
    #[cfg(feature = "commands")]
    pub(super) unselect: bool,
    /// The texts of `postMessage` from the turns up to the scene's revision.
    #[cfg(feature = "surfaces")]
    messages: Vec<exact_core_engine::SurfaceMessage>,
    /// Where the turns up to the scene's revision moved videos with `fastSeek`.
    #[cfg(feature = "videos")]
    pub(super) seeks: Vec<(u32, f64)>,
    #[cfg(feature = "sounds")]
    pub(super) sounds: Box<crate::sounds::Sounds>,
    presented: Option<Painted>,
    typed: HashMap<u32, String>,
    scroll: HashMap<u32, f32>,
    pictures: HashMap<String, crate::Picture>,
    revision: Option<u64>,
    pub(super) dirty: bool,
    pub(super) held: bool,
}

/// Where a window posts the work of its collection.
trait Store: exact_origin_start::Door<CollectionCapability> + exact_origin_start::AsyncClose {}
impl<D: exact_origin_start::Door<CollectionCapability> + exact_origin_start::AsyncClose> Store
    for D
{
}

struct Device<D> {
    wall: Option<WallPoll>,
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    calls: Option<script::CollectionCalls<exact_engine_origin::Capability>>,
    session: Started<Local, D>,
    input: Sender<Action>,
    size: (u32, u32),
    view: Display,
}

impl<D: Store> Backend for Device<D> {
    fn surface(&self) -> Surface<'_> {
        self.view.surface(&self.session.engine.0, self.size)
    }

    #[cfg(feature = "collection-windows")]
    fn report(&mut self, port: &mut super::windows::Port) {
        let engine = self.session.engine.0.engine_mut();
        port.report(engine.url(), engine.take_window_intents());
    }

    fn provider(&self) -> &impl Http {
        &()
    }
    fn aim(&mut self) -> Vec<(u32, Aimed)> {
        std::mem::take(&mut self.view.aim)
    }

    #[cfg(feature = "tray")]
    fn statuses(&self) -> &[crate::host::status::Status] {
        self.view.statuses()
    }
    #[cfg(feature = "tray")]
    fn take_ask(&mut self) -> Option<tray::Ask> {
        self.view.asks.pop_front()
    }
    fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.view.closes)
    }
    #[cfg(feature = "commands")]
    fn take_unselect(&mut self) -> bool {
        std::mem::take(&mut self.view.unselect)
    }
    #[cfg(feature = "surfaces")]
    fn take_surface_messages(&mut self) -> Vec<exact_core_engine::SurfaceMessage> {
        std::mem::take(&mut self.view.messages)
    }
    #[cfg(feature = "videos")]
    fn take_seeks(&mut self) -> Vec<(u32, f64)> {
        std::mem::take(&mut self.view.seeks)
    }
    #[cfg(feature = "sounds")]
    fn sounds(&mut self) -> &mut crate::sounds::Sounds {
        &mut self.view.sounds
    }
    fn take_screen(&mut self) -> Option<bool> {
        self.view.fill.take()
    }
    fn take_motions(&mut self) -> Vec<(u32, u32)> {
        self.session.engine.0.take_awaited_motions()
    }
    fn follow_window(&mut self, facts: WindowFacts) -> Result<(), String> {
        if facts.tell(&mut self.session.engine.0) {
            self.settle()?;
        }
        Ok(())
    }

    fn follow_hours(&mut self, hours: Option<language::Hours>) -> Result<(), String> {
        if language::follow_collection(&mut self.session.engine.0, hours) {
            self.settle()?;
        }
        Ok(())
    }

    fn show_layers(&mut self, layers: Vec<exact_core_engine::ShownLayer>) {
        self.session.engine.0.engine_mut().show_layers(layers);
    }

    fn stale(&self) -> bool {
        self.view.dirty
    }
    fn hold(&mut self) {
        self.view.held = true;
        self.view.dirty = false
    }
    fn present(
        &mut self,
        painted: Painted,
        _sizes: &[exact_image_api::ImageSize],
    ) -> Result<(), String> {
        self.view.present(&mut self.session.engine.0, painted);
        self.settle()
    }
    fn settle(&mut self) -> Result<(), String> {
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        self.receive();
        turn(&mut self.session);
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        {
            // The client's values come once, since a stream can send faster than the page settles.
            let mut streams = true;
            while self.dispatch(false, std::mem::take(&mut streams)) {
                turn(&mut self.session);
            }
        }
        // The view keeps the first scene that it reads until the window shows it.
        if self.awaits_records() {
            return Ok(());
        }
        self.view.update(&mut self.session.engine.0)?;
        #[cfg(feature = "popover-commands")]
        if self.view.told_popovers()? {
            return self.settle();
        }
        Ok(())
    }

    fn take_change(&mut self, target: Target, serial: u64) -> Option<String> {
        self.view.take_change(target, serial)
    }

    #[cfg(feature = "commands")]
    fn pick_files(&mut self, target: Target, wire: Option<&str>) -> Result<bool, String> {
        let accepted = self
            .view
            .pick_files(&mut self.session.engine.0, target, wire)?;
        self.settle()?;
        Ok(accepted)
    }

    fn input(&mut self, action: Action) -> Result<(), String> {
        #[cfg(feature = "providers")]
        let press = action.presses();
        #[cfg(feature = "collection-windows")]
        if let Action::Open(_, url) = &action {
            let engine = &mut self.session.engine.0;
            engine.open(url).map_err(|e| format!("{e:?}"))?;
            return self.settle();
        }
        self.view
            .input(&mut self.session.engine.0, &mut self.size, action)?;
        #[cfg(feature = "providers")]
        if press {
            // The replies that `settle` delivers can release calls that are not of this press.
            while self.session.engine.0.run() != Verdict::Idle {}
            self.dispatch(true, false);
        }
        self.settle()
    }

    fn deadline(&mut self) -> Option<f64> {
        let due = self.session.engine.0.timer_deadline().map(|(at, _)| at);
        self.wall.as_ref().map_or(due, |wall| wall.deadline(due))
    }
    fn wake(&mut self, now: f64) -> Result<(), String> {
        wall::run_timers(self.wall.as_mut(), now, &mut self.session.engine.0)?;
        self.settle()
    }
    fn finish(
        self,
        events: &Receiver<Action>,
        #[cfg(feature = "commands")] _: &super::windows::Ticket,
    ) -> Result<(), String> {
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        drop(self.calls);
        let notify = self.input;
        let closing = self.session.begin_close(move || {
            let _ = notify.send(Action::Wake);
        });
        drain(closing, events)
    }
}

impl<D: Store> Device<D> {
    /// Whether the first read of the records has no answer yet. An answer that the app cannot show
    /// leaves the collection `opening` with nothing outstanding.
    fn awaits_records(&self) -> bool {
        self.session.outstanding > 0 && self.session.engine.0.collection_opening()
    }

    /// Give the engine the replies and values that arrived.
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    fn receive(&mut self) {
        let Some(calls) = &mut self.calls else {
            return;
        };
        let engine = &mut self.session.engine.0;
        calls.receive(|capability, arrived| match arrived {
            script::Arrived::Reply(reply) => engine.deliver(capability, reply),
            #[cfg(feature = "providers")]
            script::Arrived::Value(sequence, value) => {
                let verdict = engine.publish_module_value(capability, sequence, value);
                while engine.run() != Verdict::Idle {}
                verdict
            }
        });
    }

    /// Send the calls that the engine released. Only those of a `press` can read the clipboard,
    /// and only its texts are written. With `streams`, the client of `dataActor` also gives what
    /// waits. Returns whether the client gave the engine something new.
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    fn dispatch(&mut self, press: bool, streams: bool) -> bool {
        use exact_engine_api::Calls;
        let Some(calls) = &mut self.calls else {
            return false;
        };
        let engine = &mut self.session.engine.0;
        let mut sent = engine.take_calls();
        let cancelled = engine.take_cancelled();
        // An action can cancel the call that it has just sent.
        sent.retain(|call| !cancelled.contains(&Collecting::info(&call.capability).ticket));
        calls.retire(|capability| cancelled.contains(&Collecting::info(capability).ticket));
        #[cfg(feature = "data-actor")]
        let acted = calls.run_actor(engine, &mut sent, press, streams);
        #[cfg(not(feature = "data-actor"))]
        let acted = {
            let _ = streams;
            false
        };
        let kind = |capability: &_| Some(Collecting::info(capability).kind);
        #[cfg(feature = "providers")]
        {
            // Only a press copies a text.
            let copied = script::copied(engine);
            let copied = if press { copied } else { Vec::new() };
            calls.send(copied, sent, |_| press, kind);
        }
        #[cfg(not(feature = "providers"))]
        calls.dispatch(sent, |_| press, kind);
        acted
    }
}

/// Deliver the store's answers, run the engine, and post the edits and reads that it released.
fn turn(session: &mut Started<Local, impl Store>) {
    session.pump();
    while session.engine.0.run() != Verdict::Idle {}
    session.post_released();
}

pub(super) fn drain<
    E: Collection,
    D: exact_origin_start::Door<E::Capability> + exact_origin_start::AsyncClose,
>(
    mut closing: exact_origin_start::Closing<E, D>,
    events: &Receiver<Action>,
) -> Result<(), String> {
    let deadline = Instant::now() + LIMIT;
    loop {
        closing = match closing.pump() {
            CloseProgress::Closing(next) => next,
            CloseProgress::Closed(outcome) => {
                return closed(
                    outcome.unsaved,
                    outcome.unconfirmed,
                    outcome.store_close.is_some(),
                );
            }
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || events.recv_timeout(remaining).is_err() {
            return Err("Closing timed out. Reopen the app and check your changes.".into());
        }
    }
}

/// What the user reads of a collection that closed.
fn closed(unsaved: usize, unconfirmed: usize, failed: bool) -> Result<(), String> {
    if unsaved > 0 || unconfirmed > 0 {
        Err(format!("Some edits may be missing ({unsaved} unsaved, {unconfirmed} unconfirmed). Reopen the app and check your changes."))
    } else if failed {
        Err("Could not close the collection. Reopen the app to recover it.".into())
    } else {
        Ok(())
    }
}

/// Whether the shown input for `node` was accepted in a turn since `from`.
#[cfg(feature = "context-menus")]
fn accepted(engine: &Collecting, node: u32, from: u64) -> bool {
    use exact_engine_api::Cause;
    engine.turns(from).iter().any(|turn| {
        let Cause::Event(Event::Shown { input, .. }) = &turn.cause else {
            return false;
        };
        let (Event::Press { node: at }
        | Event::MousePress { node: at, .. }
        | Event::Field { node: at, .. }) = input.as_ref()
        else {
            return false;
        };
        turn.verdict == Verdict::Accepted && *at == node
    })
}

/// Whether a command scrolls a list to the row with a key.
fn keyed(name: &str, args: &[Value]) -> bool {
    name == "scrollIntoView" && args.len() == 7
}

impl Display {
    /// A view with no scene yet, of an app that shows `pictures` or of one that shows none.
    pub(super) fn showing(pictures: bool) -> Self {
        Self {
            media: pictures.then(Box::default),
            ..Default::default()
        }
    }

    #[cfg(feature = "tray")]
    pub(super) fn statuses(&self) -> &[crate::host::status::Status] {
        self.placed.as_ref().map_or(&[], |placed| placed.status())
    }

    pub(super) fn surface<'a>(&'a self, engine: &'a Collecting, size: (u32, u32)) -> Surface<'a> {
        Surface {
            #[cfg(feature = "commands")]
            collection_modal: Some(self.modal_serial),
            sampling: Default::default(),
            view: View {
                snapshot: &self.scene,
                companion: &self.companion,
                menus: Some(&self.menus),
                scroll: &self.scroll,
                #[cfg(feature = "pointing")]
                across: None,
                typed: &self.typed,
                #[cfg(feature = "slider")]
                slider: None,
                #[cfg(feature = "slider")]
                suggestions: None,
                pictures: &self.pictures,
                #[cfg(feature = "artwork")]
                artwork: None,
                #[cfg(feature = "dialogs")]
                actions: None,
                plan: engine.engine().plan(),
                #[cfg(feature = "places")]
                places: false,
                focus: None,
                caret: None,
                size,
                #[cfg(feature = "custom-sidebar")]
                sidebar_host: None,
            },
            nav: &self.nav,
            media: self.media.as_deref(),
            engine: engine.engine(),
            joins_press: false,
            presented: self.presented.as_ref(),
        }
    }

    pub(super) fn present(&mut self, engine: &mut Collecting, painted: Painted) {
        self.presented = Some(painted);
        self.held = false;
        if let Some(revision) = self.revision.take() {
            let shown = Acknowledgement {
                session: self.scene.header.session,
                generation: self.scene.header.generation,
                revision,
            };
            engine.acknowledge(shown);
            // A command on something that this scene was the first to show.
            #[cfg(feature = "commands")]
            {
                let commands = engine.take_host_commands(Some(shown));
                self.obey(engine.engine(), commands);
            }
        }
    }
    /// Read the status items of the applied revision.
    #[cfg(feature = "tray")]
    fn place(&mut self, engine: &exact_core_engine::CoreEngine) {
        use crate::host::status;
        if self.placed.is_none() {
            return;
        }
        let (scene, companion) = (&self.scene, &self.companion);
        let shown = |node| {
            !self.nav.covered(scene, node)
                && !self.nav.inert(scene, companion, node)
                && !self.menus.hidden(scene, companion, node)
        };
        let commands = engine.desktop_commands(scene, shown, |_| None::<()>);
        let page = status::Page {
            snapshot: scene,
            companion,
        };
        let (placed, hidden) = page.place(commands);
        self.nav.hidden.extend(hidden);
        self.placed.get_or_insert_default().follow(placed);
    }

    fn obey(
        &mut self,
        _engine: &exact_core_engine::CoreEngine,
        commands: Vec<exact_core_engine::HostCommand>,
    ) {
        for command in commands {
            use exact_core_engine::HostCommand::*;
            match command {
                #[cfg(feature = "tray")]
                FocusWindow => self.asks.push_back(tray::Ask::Show),
                #[cfg(feature = "tray")]
                HideWindow => self.asks.push_back(tray::Ask::Hide),
                Fullscreen(full) => self.fill = Some(full),
                #[cfg(feature = "commands")]
                ShowPicker {
                    id,
                    opener: _opener,
                    ..
                } => {
                    let kind = self.scene.item(id).map(|item| item.node.kind);
                    // Only a file input opens while the page does not show it.
                    if kind != Some(exact_scene::Kind::File as u32)
                        && !crate::host::displayed(&self.scene, id)
                    {
                        continue;
                    }
                    #[cfg(feature = "tray")]
                    if self.placed.as_ref().is_some_and(|p| p.pressed(_opener)) {
                        let (scene, companion) = (&self.scene, &self.companion);
                        if self.nav.covered(scene, id)
                            || self.nav.inert(scene, companion, id)
                            || self.menus.hidden(scene, companion, id)
                            || !crate::host::opens_picker(scene, companion, _engine, id, true)
                        {
                            continue;
                        }
                        self.asks.push_back(tray::Ask::Show);
                    }
                    self.aim.push((id, Aimed::Picker));
                    self.dirty = true;
                }
                _ => {}
            }
        }
    }

    /// Hand the scroll commands of the last turns to the window, which owns the offsets.
    fn scroll(
        &mut self,
        engine: &exact_core_engine::CoreEngine,
        commands: Vec<(String, Vec<Value>)>,
    ) {
        let inert = |node| {
            self.nav.covered(&self.scene, node)
                || self.nav.inert(&self.scene, &self.companion, node)
                || self.menus.hidden(&self.scene, &self.companion, node)
        };
        for (name, args) in commands {
            let aim = if keyed(&name, &args) {
                reveal::row_aim(engine, &args).map(|(list, aim)| (list, Aimed::ScrollWithin(aim)))
            } else if name == "scrollIntoView" {
                let id = args.first().and_then(Value::as_str);
                let node = id.and_then(|id| reveal::named(&self.companion, id, inert));
                node.map(|node| (node, Aimed::Reveal(Align::read(&args[1..]))))
            } else {
                reveal::scroll_by(&args).and_then(|(id, delta)| {
                    let (companion, scene) = (&self.companion, &self.scene);
                    let node = reveal::scroller_in_front(engine, companion, scene, &id, inert)?;
                    Some((node, Aimed::ScrollBy(delta)))
                })
            };
            self.dirty |= aim.is_some();
            self.aim.extend(aim);
        }
    }

    pub(super) fn update(&mut self, engine: &mut Collecting) -> Result<(), String> {
        #[cfg(feature = "sounds")]
        {
            let now = engine.engine().now_ms();
            let ops = engine.take_sounds(self.sounds.voices(now));
            self.sounds.add(engine.engine().plan(), now, ops);
        }
        let commands = engine.take_host_commands(None);
        self.obey(engine.engine(), commands);
        self.closes |= engine.take_window_close();
        #[cfg(feature = "popover-commands")]
        self.popovers.hear(engine);
        if !self.held && self.revision.is_none() {
            #[cfg(feature = "commands")]
            if engine.take_terminal_dialog_change() {
                self.launches = links::Launches::default();
                self.modal_serial += 1;
                self.dirty = true;
            }
            let scrolls = engine.take_scroll_commands();
            // Mounted now, a row is in the revision that the scrolls after it read.
            for (_, args) in scrolls.iter().filter(|(name, args)| keyed(name, args)) {
                engine.engine_mut().mount_list_row(args);
            }
            if let Some((delta, companion)) =
                engine.take_revision_with_terminal(Some(&self.companion))?
            {
                if self.scene.header.revision == 0 {
                    let plan = engine.engine().plan();
                    #[cfg(feature = "tray")]
                    {
                        self.placed = crate::host::status::uses(plan).then(Default::default);
                    }
                    if cfg!(any(feature = "context-menus", feature = "tray"))
                        || api::origin::field_actions(plan)
                    {
                        self.identity = Some(engine.shown_identity());
                    }
                }
                #[cfg(feature = "commands")]
                {
                    self.launches = links::Launches::default();
                }
                self.scene.apply(&delta)?;
                if let Some(media) = self.media.as_deref_mut() {
                    media.read(engine.engine())?;
                }
                let core = engine.engine();
                let nav = Navigation::read(&self.scene, &companion, Default::default());
                let previous = std::mem::replace(&mut self.nav, nav);
                if let Some(visit) = core.back_top_visit() {
                    // The app can read top(nav) without mounting a scene entry for that visit.
                    self.nav.visit = visit;
                    self.nav.back = true;
                }
                if self.nav.visit != previous.visit || self.nav.panels != previous.panels {
                    self.editor = None;
                    self.typed.clear();
                    #[cfg(feature = "context-menus")]
                    self.menus.dismiss(0);
                }
                if let Some(edit) = &mut self.editor {
                    let t = edit.target;
                    if self.scene.item(t.node).is_none_or(|i| {
                        i.node.generation != t.generation
                            || i.node.flags & exact_scene::flag::DISABLED != 0
                    }) || companion.authored_inert(&self.scene, t.node)
                        || self.nav.covered(&self.scene, t.node)
                    {
                        self.editor = None;
                    } else if let Some(value) =
                        companion.nodes.get(&t.node).and_then(|m| m.value.as_ref())
                    {
                        if edit
                            .changed
                            .as_ref()
                            .or(edit.initial.as_ref())
                            .is_some_and(|last| last != value)
                        {
                            edit.initial = Some(value.clone());
                            edit.changed = None;
                        }
                    }
                }
                self.companion = companion;
                #[cfg(feature = "tray")]
                self.place(engine.engine());
                self.typed.retain(|node, _| {
                    self.companion
                        .nodes
                        .get(node)
                        .is_some_and(|m| m.value.is_none())
                });
                self.revision = Some(delta.header.revision);
                self.dirty = true;
            } else {
                // A dialog command can change the active scope without changing any nodes.
                let open = engine.engine().open_modals();
                if self.companion.open_modals != open {
                    self.companion.open_modals = open;
                    self.dirty = true;
                }
                self.dirty |= crate::host::Media::follow(&mut self.media, engine.engine())?;
                // A `showPicker` waited for this look at the scene.
                #[cfg(feature = "commands")]
                {
                    let commands = engine.take_host_commands(None);
                    self.obey(engine.engine(), commands);
                }
            }
            self.scroll(engine.engine(), scrolls);
            // A frame in flight can hold back the revision that shows a new canvas. Its messages
            // stay in the engine until then.
            #[cfg(feature = "surfaces")]
            self.messages.extend(engine.take_surface_messages());
            #[cfg(feature = "videos")]
            for (id, second) in engine.take_video_seeks() {
                let node = crate::host::editor_node(&self.companion, &id);
                self.seeks.extend(node.map(|node| (node, second)));
            }
            let open = self.menus.hint.is_some();
            #[cfg(feature = "context-menus")]
            let open = open || !self.menus.stack.is_empty();
            if open && self.dirty {
                self.menus.refresh(&self.scene, &self.companion, |n| {
                    self.nav.covered(&self.scene, n)
                });
            }
            #[cfg(feature = "popover-commands")]
            self.run_popovers();
            #[cfg(feature = "context-menus")]
            if let Some(Asked { menu, action, text }) = self.asked.take() {
                let ran = action.is_none_or(|(node, from)| accepted(engine, node, from));
                let shows = ran && !engine.take_prevented();
                if let Some((node, text)) = text {
                    let reached = self.scene.item(node).is_some()
                        && !self.nav.covered(&self.scene, node)
                        && !self.nav.inert(&self.scene, &self.companion, node)
                        && !self.companion.behind_dialog(&self.scene, node);
                    let _ = text.send(shows && reached);
                }
                let next = menu.filter(|_| shows).and_then(|menu| {
                    let covered = |n| self.nav.covered(&self.scene, n);
                    let open = &self.menus.stack;
                    let next = self.companion.rebind(&self.scene, &menu, open, covered);
                    next.filter(|next| next.same_menu(&menu))
                });
                if let Some(menu) = next {
                    self.open_menu(menu);
                }
            }
            #[cfg(feature = "commands")]
            for (id, edit) in engine.take_editor_commands() {
                if let Some(node) = crate::host::editor_node(&self.companion, &id) {
                    self.aim.push((node, Aimed::Edit(edit)));
                    self.dirty = true;
                } else {
                    crate::host::unformatted(&edit, crate::host::NO_MARKDOWN);
                }
            }
            #[cfg(feature = "commands")]
            if engine.take_selection_clear() {
                self.unselect = true;
                self.dirty = true;
            }
        }
        #[cfg(feature = "popover-commands")]
        self.tell_popovers(engine)?;
        Ok(())
    }

    /// Run the command of a button for its popover, or show a context menu.
    #[cfg(feature = "context-menus")]
    fn open_menu(&mut self, menu: Binding) {
        if menu.anchor.is_some() {
            self.menus.replace_context(&menu);
        }
        if self.menus.open(&menu).is_some() && self.companion.only_shows(menu.opener.node) {
            return;
        }
        let manual = |id| self.companion.panel(id).is_some_and(|p| p.manual);
        self.dirty |= self.menus.activate_with(menu, manual);
    }

    pub(super) fn take_change(&mut self, target: Target, serial: u64) -> Option<String> {
        let edit = self
            .editor
            .as_mut()
            .filter(|e| e.target == target && self.focus_serial == serial)?;
        edit.changed
            .take()
            .filter(|s| Some(s) != edit.initial.as_ref())
    }

    #[cfg(feature = "commands")]
    fn dialog(
        &self,
        engine: &mut Collecting,
        button: Option<(Target, &str)>,
        name: &str,
        release: Option<exact_engine_api::MouseRelease>,
    ) -> Result<(), String> {
        let Some(dialog) = self.companion.dialog(name) else {
            return Ok(());
        };
        let generation = self
            .scene
            .item(dialog)
            .ok_or("Missing dialog")?
            .node
            .generation;
        let (node, stamp) = button
            .map(|(t, _)| (t.node, t.generation))
            .unwrap_or((dialog, generation));
        let input = exact_engine_api::DialogInput {
            release,
            dialog,
            generation,
            name: name.into(),
            command: button.map(|(_, action)| action.into()),
            top: self.companion.open_modals.last().cloned(),
        };
        let target = Target {
            visit: 0,
            node,
            generation: stamp,
        };
        self.shown_field(engine, target, FieldAction::Dialog(Box::new(input)))
    }

    fn field(
        &self,
        engine: &mut Collecting,
        target: Target,
        action: FieldAction,
    ) -> Result<(), String> {
        if !engine.engine().terminal_handles_field(target.node, &action) {
            return Ok(());
        }
        self.shown_field(engine, target, action)
    }

    fn shown_field(
        &self,
        engine: &mut Collecting,
        target: Target,
        action: FieldAction,
    ) -> Result<(), String> {
        self.shown(
            engine,
            target.generation,
            Event::Field {
                node: target.node,
                action,
            },
        )
    }

    fn shown(&self, engine: &mut Collecting, generation: u32, event: Event) -> Result<(), String> {
        let identity = self.identity.ok_or("Missing collection presentation")?;
        match engine.post_shown(identity, self.scene.header.revision, generation, event) {
            Verdict::Queued => Ok(()),
            why => Err(format!("Collection field action refused: {why:?}")),
        }
    }

    #[cfg(feature = "commands")]
    pub(super) fn pick_files(
        &mut self,
        engine: &mut Collecting,
        target: Target,
        wire: Option<&str>,
    ) -> Result<bool, String> {
        if !engine.engine().posted_is_empty() {
            return Ok(false);
        }
        let before = engine.next_turn_index();
        self.shown_field(engine, target, FieldAction::Files(wire.map(str::to_owned)))?;
        // run() can return an unrelated timer refusal. Only this input's
        // recorded disposition permits the worker to publish the copies.
        engine.run();
        let accepted = accepted(engine, target.node, before);
        if accepted
            && self.media.is_none()
            && engine
                .engine()
                .plan()
                .nodes
                .iter()
                .any(|n| n.node_type == exact_schema::NodeType::Image as u8)
        {
            self.media = Some(Box::default());
        }
        Ok(accepted)
    }

    pub(super) fn input(
        &mut self,
        engine: &mut Collecting,
        size: &mut (u32, u32),
        action: Action,
    ) -> Result<(), String> {
        #[cfg(feature = "popover-commands")]
        self.popovers.press(&action);
        let event = match action {
            Action::Size(w, h) => {
                *size = worker::dimensions(w, h)?;
                engine.resize(viewport(*size));
                self.dirty = true;
                return Ok(());
            }
            Action::Choice(target, text, typing, reply) => {
                let core = engine.engine_mut();
                if let Some(node) = groups::seek(core, target, &text, typing, reply) {
                    self.aim.extend(groups::destination(core, node));
                    self.dirty = true;
                }
                return Ok(());
            }
            Action::Hint(opener) => {
                self.menus.hint = opener.and_then(|t| {
                    self.companion
                        .hint_binding(&self.scene, t.node, |n| self.nav.covered(&self.scene, n))
                        .map(Box::new)
                });
                self.dirty = true;
                return Ok(());
            }
            Action::Reach(owner, focused, stops, reach) => {
                let core = engine.engine_mut();
                let item = core.reach_item(owner.node, focused, &stops, &reach);
                self.dirty |= item.is_some();
                let aims = item.map(|(item, _)| reveal::item_aims(item));
                self.aim.extend(aims.into_iter().flatten());
                return Ok(());
            }
            #[cfg(feature = "tray")]
            Action::Status(_, node, generation) => {
                let placed = self.placed.as_mut();
                if !placed.is_some_and(|placed| placed.press(node, generation)) {
                    return Ok(());
                }
                return self.shown(engine, generation, Event::Press { node });
            }
            #[cfg(feature = "notifications")]
            Action::Reminder(tap) => {
                match tap {
                    reminders::Tap::Open(url) => reminders::open(engine, &url),
                    reminders::Tap::Run(event) => {
                        reminders::run(&event, |package, name, decode| {
                            engine.module_activation(package, name, decode)
                        })
                    }
                }
                return Ok(());
            }
            #[cfg(feature = "surfaces")]
            Action::Drawn(event) => return event.apply(engine),
            #[cfg(feature = "videos")]
            Action::Played(event) => return event.collect(engine),
            Action::Moved(ended) => {
                engine.post(ended.event());
                return Ok(());
            }
            Action::Back(_) => {
                let core = engine.engine();
                let modal = self.companion.open_modals.last();
                if modal != core.open_modals().last()
                    || self.nav.back.then_some(self.nav.visit) != core.back_top_visit()
                {
                    return Ok(());
                }
                if let Some(id) = modal {
                    #[cfg(feature = "commands")]
                    return self.dialog(engine, None, id, None);
                    #[cfg(not(feature = "commands"))]
                    {
                        engine.close_terminal_modal_silently(id);
                        return Ok(());
                    }
                }
                if !self.nav.back {
                    return Ok(());
                }
                Event::Back
            }
            #[cfg(feature = "commands")]
            Action::Link(t, request) => return self.follow(engine, t, request),
            #[cfg(feature = "commands")]
            Action::Hover(t, bounds, mouse)
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .is_some_and(|m| m.has_hover) =>
            {
                return self.field(engine, t, FieldAction::Hover(bounds, mouse));
            }
            Action::Intersect(t, seen) => {
                let (inside, ratio) = (seen.inside, seen.ratio);
                return self.field(engine, t, FieldAction::Intersect { inside, ratio });
            }
            Action::Resize(t) => return self.field(engine, t, FieldAction::Resize),
            #[cfg(feature = "gtk-refresh")]
            Action::Refresh(t) => return self.field(engine, t, FieldAction::Refresh),
            Action::Truncation(t) => return self.field(engine, t, FieldAction::Truncation),
            #[cfg(feature = "context-menus")]
            Action::Dismiss(_, _, depth) => {
                self.menus.dismiss_branch(depth);
                self.dirty = true;
                return Ok(());
            }
            #[cfg(feature = "context-menus")]
            Action::Context(t, ask, text) => {
                let (action, owner) = self.companion.context_owners(&self.scene, t.node);
                let _ = engine.take_prevented();
                let menu = owner.and_then(|node| {
                    let covered = |n| self.nav.covered(&self.scene, n);
                    self.companion
                        .context_binding(&self.scene, node, ask.anchor, covered)
                });
                self.asked = Some(Asked {
                    menu,
                    action: action.map(|n| (n, engine.next_turn_index())),
                    text: text.filter(|_| owner.is_none()).map(|text| (t.node, text)),
                });
                let Some(node) = action else { return Ok(()) };
                let generation = self.scene.item(node).ok_or("Missing element")?;
                let generation = generation.node.generation;
                let action = FieldAction::ContextMenu(Box::new(ask.of(node)));
                return self.shown(engine, generation, Event::Field { node, action });
            }
            #[cfg(feature = "context-menus")]
            Action::Menu(t, ..) | Action::Click(t, _) | Action::Press(t)
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .is_some_and(|m| m.popover.is_some()) =>
            {
                let covered = |n| self.nav.covered(&self.scene, n);
                let open = &self.menus.stack;
                let menu = self
                    .companion
                    .menu_binding(&self.scene, t.node, open, covered);
                if menu.is_none() {
                    return Ok(());
                }
                let _ = engine.take_prevented();
                let acts = self.companion.nodes[&t.node].has_press;
                let turn = acts.then(|| (t.node, engine.next_turn_index()));
                self.asked = Some(Asked {
                    menu,
                    action: turn,
                    text: None,
                });
                if !acts {
                    return Ok(());
                }
                let release = match action {
                    Action::Menu(_, _, release) => release,
                    Action::Click(_, release) => Some(release),
                    _ => None,
                };
                let press = Event::Press { node: t.node };
                let event = release.map_or(press, |r| r.press(t.node));
                return self.shown(engine, t.generation, event);
            }
            Action::Click(t, _) | Action::Press(t) => {
                let (event, release) = if let Action::Click(_, sample) = action {
                    (sample.press(t.node), Some(sample))
                } else {
                    (Event::Press { node: t.node }, None)
                };
                #[cfg(feature = "commands")]
                if let Some(meta) = self
                    .companion
                    .nodes
                    .get(&t.node)
                    .filter(|m| m.href.is_some())
                {
                    // A shortcut can run its declared press handler, never the default link action.
                    return if meta.has_press {
                        self.shown(engine, t.generation, event)
                    } else {
                        Ok(())
                    };
                }
                #[cfg(feature = "commands")]
                if let Some((cmd, id)) = self
                    .companion
                    .nodes
                    .get(&t.node)
                    .and_then(|meta| meta.dialog_command.as_ref())
                {
                    return self.dialog(engine, Some((t, cmd)), id, release);
                }
                if release.is_some() && self.identity.is_some() {
                    return self.shown(engine, t.generation, event);
                }
                event
            }
            #[cfg(feature = "commands")]
            Action::Check(t, release) => {
                // Both inputs name the displayed mount. Core checks it again at delivery.
                let toggle = FieldAction::Control(exact_engine_api::ControlEdit::Toggle);
                self.shown_field(engine, t, toggle)?;
                let press = release.map_or(Event::Press { node: t.node }, |r| r.press(t.node));
                return self.shown(engine, t.generation, press);
            }
            #[cfg(feature = "commands")]
            Action::Control(t, edit) => {
                return self.shown_field(engine, t, FieldAction::Control(edit));
            }
            #[cfg(feature = "commands")]
            Action::Contact(t, contact) => {
                return self.shown_field(engine, t, FieldAction::Contact(contact));
            }
            #[cfg(feature = "commands")]
            Action::Select(t, selection) => {
                return self.shown_field(engine, t, FieldAction::Select(selection));
            }
            #[cfg(feature = "commands")]
            Action::Choose(t, _, choice) => {
                return self.shown_field(engine, t, FieldAction::Choose(choice));
            }
            #[cfg(feature = "commands")]
            Action::Pick(t, _, text) => {
                return self.shown(engine, t.generation, Event::Text { node: t.node, text });
            }
            Action::Editor(t, n, true, other)
                if self.identity.is_some() && n > self.focus_serial =>
            {
                self.focus_serial = n;
                let initial = engine.engine().terminal_needs_commit(t.node).then(|| {
                    crate::paint::field_value(&self.scene, &self.companion, &self.typed, t.node)
                        .to_owned()
                });
                self.editor = Some(Edit {
                    target: t,
                    initial,
                    changed: None,
                });
                return self.field(engine, t, FieldAction::Focus(other));
            }
            Action::Change(t, value) => return self.field(engine, t, FieldAction::Change(value)),
            #[cfg(feature = "commands")]
            Action::Formats(t, selection) => {
                return self.field(engine, t, FieldAction::Formats(selection));
            }
            Action::Editor(t, n, false, other)
                if n == self.focus_serial
                    && self.editor.as_ref().is_some_and(|e| e.target == t) =>
            {
                self.editor = None;
                return self.field(engine, t, FieldAction::Blur(other));
            }
            Action::Submit(t, n)
                if n == self.focus_serial
                    && self.editor.as_ref().is_some_and(|e| e.target == t) =>
            {
                return self.field(engine, t, FieldAction::Submit);
            }
            Action::Edit(t, _, text) => {
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .and_then(|m| m.preferences.as_deref())
                    .is_some_and(|p| p.read_only)
                {
                    return Ok(());
                }
                if let Some(edit) = self
                    .editor
                    .as_mut()
                    .filter(|e| e.target == t && e.initial.is_some())
                {
                    edit.changed = Some(text.clone());
                }
                self.typed.insert(t.node, text.clone());
                self.dirty = true;
                Event::Text { node: t.node, text }
            }
            Action::Scroll(t, position)
                if self
                    .presented
                    .iter()
                    .flat_map(|p| &p.scrollers)
                    .any(|p| p.node == t.node) =>
            {
                // GTK reports every pixel for an observer, including steps inside the buffer.
                let core = engine.engine();
                if core.posted_is_empty()
                    && core
                        .scroll_quiet_interval(t.node)
                        .is_some_and(|(lo, hi)| (lo..hi).contains(&position.offset))
                    && core.scroll_moves_observers(t.node)
                    && engine.move_quiet_window(t.node, position.offset)
                {
                    return Ok(());
                }
                Event::Scroll {
                    node: t.node,
                    motion: ScrollMotion::Offset(position.offset),
                    position: Some(position),
                }
            }
            _ => return Ok(()),
        };
        engine.post(event);
        Ok(())
    }
}

#[cfg(test)]
#[path = "origin_tests.rs"]
pub(super) mod tests;
