//! GTK owns native editing and the display clock. The worker owns the session.
#[cfg(feature = "app-code-background")]
pub fn try_headless_background() -> Result<bool, String> {
    entry::try_headless_background()
}

#[cfg(not(feature = "app-code-background"))]
#[inline(always)]
pub fn try_headless_background() -> Result<bool, String> {
    Ok(false)
}

#[cfg(feature = "account")]
pub mod account;
#[cfg(all(
    feature = "app-code",
    any(feature = "commands", feature = "queries", feature = "origin")
))]
pub mod app_code;
mod details;
mod disclosure;
#[cfg(feature = "documents-host")]
pub mod documents;
#[cfg(any(
    feature = "script",
    all(feature = "providers", feature = "origin"),
    all(feature = "app-code", feature = "origin")
))]
pub mod script;
#[cfg(feature = "documents")]
pub use documents::run as run_documents;
#[cfg(feature = "script")]
pub use script::run as run_script;
mod actions;
mod active;
#[cfg(feature = "activities")]
pub mod activity;
mod announce;
mod appearance;
mod backend;
#[cfg(feature = "camera")]
pub mod camera;
#[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
#[path = "../trials/gtk/canvas.rs"]
pub mod canvas;
#[cfg(feature = "clipboard-read")]
mod clipboard_read;
#[cfg(feature = "commands")]
mod commands;
#[cfg(feature = "commands")]
mod contacts;
#[cfg(all(feature = "commands", any(feature = "local", feature = "reads")))]
pub mod data;
#[cfg(feature = "wayland-desktop")]
mod direct;
#[cfg(feature = "transfers")]
mod drag;
#[cfg(feature = "providers")]
pub mod editor;
#[cfg(feature = "facts")]
mod facts;
mod folders;
mod fonts;
#[cfg(feature = "commands")]
mod forms;
#[cfg(feature = "notifications")]
mod reminders;
#[cfg(feature = "facts")]
pub use facts::run_facts;
mod clicks;
#[cfg(all(test, feature = "origin"))]
mod close_tests;
mod gesture;
mod ground;
mod groups;
mod heif;
mod places;
mod recovery;
#[cfg(feature = "reads")]
pub(crate) use heif::decoded_size as heif_size;
#[cfg(test)]
mod focus;
mod height;
mod hint;
mod inline;
mod keydown;
pub(crate) mod language;
mod layers;
#[cfg(feature = "commands")]
mod markdown;
mod motion;
mod native;
#[cfg(feature = "commands")]
mod pads;
#[cfg(any(feature = "commands", feature = "documents"))]
mod path_bar;
mod photo;
#[cfg(feature = "popover-commands")]
mod popover_commands;
mod present;
mod raster;
#[cfg(feature = "reader")]
pub mod reader;
#[cfg(feature = "gtk-refresh")]
mod refresh;
#[cfg(feature = "showcase")]
pub mod regions;
mod reorder;
mod screen;
mod scroll;
#[cfg(feature = "custom-sidebar")]
mod sidebar;
mod text;
#[cfg(feature = "tray")]
mod tray;
#[cfg(feature = "orientation")]
mod turn;
/// The build gives an app that reads the orientation to no presenter without the feature.
#[cfg(not(feature = "orientation"))]
#[path = "desktop/no_turn.rs"]
mod turn;
#[cfg(feature = "uniform")]
mod uniform;
#[cfg(feature = "signed-updates")]
pub mod updates;
mod vector;
#[cfg(feature = "providers")]
pub mod views;
#[cfg(all(test, any(feature = "origin", feature = "signed-live")))]
mod wait_tests;
#[cfg(feature = "showcase")]
pub use vector::draw_static;
mod entry;
#[cfg(any(feature = "wall-clock", feature = "origin"))]
pub(crate) mod wall;
mod widgets;
#[cfg(feature = "commands")]
mod windows;
mod worker;
pub use entry::LaunchUrl;
use entry::{new_window, package_for};
#[cfg(feature = "commands")]
mod workspace;
#[cfg(feature = "world-trial")]
#[path = "../trials/gtk/world_backend.rs"]
pub mod world;
use crate::{settings, Http};
use announce::announce;
use exact_linux_api as api;
use exact_scene::Kind;
#[cfg(feature = "reads")]
pub use folders::reads;
pub(crate) use folders::*;
use futures_channel::mpsc::{unbounded, UnboundedSender};
use futures_util::{
    future::{select, Either},
    StreamExt,
};
use ground::Ground;
use gtk4::{
    accessible::Property, cairo, gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*,
    Button, DrawingArea, Entry, Fixed, Label, Widget, Window,
};
use native::Native;
use scroll::place;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::mpsc::{self, Sender},
    thread,
};
use widgets::{drawing_area, recycle, refill, Widgets};
use worker::{Action, Background, Control, Frame, Receipt, Target};

struct WindowState {
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    projected: canvas::Display,
    #[cfg(feature = "transfers")]
    transfers: drag::Controller,
    #[cfg(feature = "commands")]
    commands: Option<commands::Menus>,
    #[cfg(feature = "commands")]
    workspace: Option<workspace::Workspace>,
    #[cfg(feature = "commands")]
    unshown: forms::files::UnshownDialog,
    #[cfg(feature = "tray")]
    tray: Option<tray::Tray>,
    gesture: Option<gesture::Attach>,
    motion: Option<Box<dyn motion::Play>>,
    reorder: Option<reorder::Update>,
    receipt: Rc<Cell<Receipt>>,
    name: String,
    url: String,
    window: Window,
    ground: Ground,
    #[cfg(feature = "uniform")]
    stages: uniform::Stages,
    #[cfg(feature = "world-trial")]
    game_output: Option<world::Output>,
    fixed: Fixed,
    pins: Rc<scroll::Pins>,
    layers: layers::Display,
    editors: Rc<native::Editors>,
    groups: groups::Keys,
    body: gtk4::ScrolledWindow,
    #[cfg(feature = "custom-sidebar")]
    sidebar: Option<Box<sidebar::SidebarPane>>,
    card: Rc<native::DialogSlot>,
    /// The page's text is in the colours of its ground, which are not GTK's.
    page_ink: native::Background,
    card_background: native::Background,
    veil: native::Background,
    mounts: native::Mounts,
    return_to: Option<glib::WeakRef<Widget>>,
    back: Option<Button>,
    visit: Rc<Cell<Option<u64>>>,
    serial: Rc<Cell<u64>>,
    widgets: Widgets,
    spare: Option<Widgets>,
    /// The editors in closed disclosures, with their selection and undo.
    parked: Widgets,
    details: details::Details,
    actions: actions::Offered,
    active: active::Shown,
    sources: raster::Sources,
    #[cfg(feature = "providers")]
    views: views::Registry,
    input: Sender<Action>,
}

#[cfg(feature = "origin")]
mod opening;
#[cfg(feature = "origin")]
mod origin;

#[cfg(feature = "origin")]
pub use origin::run_product as run_origin;
#[cfg(all(feature = "origin", feature = "script"))]
pub use origin::run_script_product as run_origin_script;

#[cfg(feature = "sounds")]
mod sound;
mod start;
#[cfg(feature = "surfaces")]
mod surface;
#[cfg(feature = "videos")]
mod video;
#[cfg(all(feature = "providers", feature = "commands"))]
pub use start::run_provider_windows;
#[cfg(feature = "queries")]
pub use start::run_queries;
#[cfg(all(feature = "query-clock", feature = "commands"))]
pub use start::run_query_windows;
#[cfg(feature = "sends")]
pub use start::run_sends;
pub use start::{present, run};
#[cfg(feature = "providers")]
pub use start::{present_providers, run_providers, Embedded};

include!("desktop_window.rs");

async fn session(
    name: String,
    options: Options,
    launch: impl FnOnce(text::Font, worker::Channels) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let dev = options.dev;
    let (failure_title, font) = (options.failure_title(), options.font());
    #[cfg(feature = "world-trial")]
    let game = options.game;
    #[cfg(feature = "commands")]
    let (window, input, events, port, kept, closing) = match options.member {
        Some(m) => (
            m.window,
            m.input,
            m.events,
            Some(m.port),
            m.kept,
            Some(m.closing),
        ),
        None => {
            let (input, events) = mpsc::channel();
            (new_window(&name), input, events, None, Rc::default(), None)
        }
    };
    #[cfg(not(feature = "commands"))]
    let window = new_window(&name);
    // GTK asks the last controller of a window first, so a shortcut of the app comes before it.
    #[cfg(feature = "gtk-refresh")]
    refresh::hear_key(&window);
    #[cfg(feature = "providers")]
    if let Some((width, height)) = options.size {
        window.set_default_size(width, height);
    }
    let ground: Ground = glib::Object::new();
    ground.set_size_request(320, 360);
    let fixed = native::container();
    let overlay = gtk4::Overlay::new();
    overlay.set_child(Some(&ground));
    #[cfg(feature = "world-trial")]
    if let Some((_, tx)) = &game {
        tx.send(world::Prompt::new(&window))
            .map_err(|_| "game prompt unavailable")?;
    }
    #[cfg(feature = "world-trial")]
    let game_output = game
        .as_ref()
        .map(|(mode, _)| world::Output::new(mode, &overlay));
    overlay.add_overlay(&fixed);
    let scroll = gtk4::ScrolledWindow::builder().child(&overlay).build();
    let root = gtk4::Overlay::new();
    #[cfg(not(feature = "commands"))]
    let (input, events) = mpsc::channel();
    #[cfg(feature = "custom-sidebar")]
    let sidebar = options
        .custom_sidebar
        .then(|| Box::new(sidebar::SidebarPane::new(&scroll)));
    #[cfg(feature = "custom-sidebar")]
    let content: &gtk4::Widget = match &sidebar {
        Some(pane) => pane.paned.upcast_ref(),
        None => scroll.upcast_ref(),
    };
    #[cfg(not(feature = "custom-sidebar"))]
    let content: &gtk4::Widget = scroll.upcast_ref();
    #[cfg(not(feature = "uniform"))]
    root.set_child(Some(content));
    #[cfg(feature = "uniform")]
    let stage = uniform::Stage::new(&name, &scroll);
    #[cfg(feature = "uniform")]
    {
        root.set_child(Some(&stage));
        root.add_overlay(content);
        root.set_measure_overlay(content, true);
    }
    #[cfg(feature = "origin")]
    ground
        .imp()
        .start_collection(options.collection, &window, &root);
    let card = Rc::new(native::DialogSlot::new(&root));
    #[cfg(feature = "showcase")]
    if let Some(signal) = options.sample_failure {
        regions::warn(&root, signal);
    }
    let editors = native::Editors::watch(&window, input.clone());
    #[cfg(feature = "commands")]
    let workspace = port
        .as_ref()
        .and_then(|p| p.workspace.as_ref())
        .map(|spec| workspace::Workspace::new(&window, &fixed, input.clone(), spec));
    #[cfg(feature = "commands")]
    let page = options.commands.as_ref().is_some_and(|p| p.page);
    inline::copy_keys(&window, &editors);
    #[cfg(feature = "commands")]
    let commands = options.commands.map(|policy| {
        commands::Menus::attach(
            &window,
            &root,
            policy,
            editors.clone(),
            input.clone(),
            workspace.as_ref().map(|w| w.actions.clone()),
        )
    });
    if window.child().is_none() {
        window.set_child(Some(&root));
    }
    let visit = Rc::new(Cell::new(None));
    let back = entry::back_button(
        &window,
        options.system_titlebar,
        input.clone(),
        visit.clone(),
    );
    let keys = gtk4::EventControllerKey::new();
    let tx = input.clone();
    let visible = visit.clone();
    let modal = card.clone();
    let focused = editors.clone();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if (key == gdk::Key::Escape && modal.is_open())
            || key == gdk::Key::Left
                && (mods & gtk4::accelerator_get_default_mod_mask()) == gdk::ModifierType::ALT_MASK
        {
            if weak.upgrade().is_some_and(|w| focused.composing(&w)) {
                return glib::Propagation::Proceed;
            }
            if let Some(v) = visible.get() {
                let _ = tx.send(Action::Back(v));
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    native::yields::watch(&window);
    scroll::wheel::route(&window);
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    let follow_canvas_scale = options.follow_canvas_scale;
    #[cfg(not(all(feature = "canvas-trial", exact_canvas_draw)))]
    let follow_canvas_scale = false;
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    if follow_canvas_scale {
        canvas::watch_window(&window, &scroll, input.clone());
    }
    if !follow_canvas_scale {
        let tx = input.clone();
        #[cfg(feature = "custom-sidebar")]
        let split = sidebar.as_ref().map(|pane| pane.paned.downgrade());
        scroll::watch_size(&scroll, move |w, h| {
            #[cfg(feature = "custom-sidebar")]
            if let Some(paned) = split.as_ref().and_then(|p| p.upgrade()) {
                return sidebar::report(&paned, &tx, w, h);
            }
            let _ = tx.send(Action::Size(w, h));
        });
    }
    let (close, mut closed) = unbounded();
    #[cfg(feature = "signed-live")]
    let display = options
        .live
        .map(|cancelled| updates::live::Display::new(cancelled, close.clone()));
    #[cfg(all(
        feature = "signed-network",
        feature = "signed-live",
        feature = "vulkan-canvas"
    ))]
    if let Some(probe) = options.live_queries {
        probe.arm(close.clone());
    }
    #[cfg(feature = "signed-updates")]
    let first = Cell::new(options.witness.map(|w| (w, close.clone())));
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    let projected = canvas::Display::new(close.clone(), options.canvas_exit.is_some());
    #[cfg(feature = "commands")]
    let grouped = port.is_some();
    #[cfg(not(feature = "commands"))]
    let grouped = false;
    let parent = (dev && !grouped).then(|| {
        let source = worker::watch_parent(0, close.clone());
        source.attach(None);
        source
    });
    #[cfg(any(feature = "commands", feature = "app-code-life"))]
    {
        #[cfg(feature = "commands")]
        let watch_active = page;
        #[cfg(not(feature = "commands"))]
        let watch_active = false;
        if watch_active || cfg!(feature = "app-code-life") {
            let tx = input.clone();
            window.connect_is_active_notify(move |w| {
                let active = if cfg!(feature = "app-code-life") {
                    w.is_active() && w.is_visible()
                } else {
                    w.is_active()
                };
                let _ = tx.send(Action::Active(active));
            });
            #[cfg(feature = "app-code-life")]
            {
                let tx = input.clone();
                window.connect_visible_notify(move |w| {
                    let _ = tx.send(Action::Active(w.is_active() && w.is_visible()));
                });
            }
        }
    }
    #[cfg(all(feature = "commands", not(feature = "tray")))]
    drop(kept);
    let asks = options.before_unload.clone();
    let (page, tx) = (ground.downgrade(), input.clone());
    let request = Rc::new(move || {
        let shown = page.upgrade().is_some_and(|page| page.imp().first.get());
        if !(asks.get() && shown && tx.send(Action::RequestClose).is_ok()) {
            #[cfg(feature = "commands")]
            if let Some(closing) = &closing {
                closing.store(true, std::sync::atomic::Ordering::Release);
            }
            let _ = close.unbounded_send(Ok(()));
        }
    });
    // Before the handler that closes the window, so that this one can hide it.
    #[cfg(feature = "tray")]
    let tray = options.tray.map(|spec| {
        let request = request.clone();
        let quit: Box<dyn Fn()> = Box::new(move || request());
        #[cfg(feature = "commands")]
        let quit = port.as_ref().map_or(quit, |port| Box::new(port.quit()));
        #[cfg(not(feature = "commands"))]
        let kept = Rc::default();
        let tray = tray::Tray::new(&window, &ground, input.clone(), spec, kept, quit);
        #[cfg(feature = "notifications")]
        if let Some(counts) = options.badges {
            tray.follow_badge(counts);
        }
        tray
    });
    // A pending kinetic scroll can still ask for its frame clock in the
    // same main-loop iteration. Keep the window mapped until the loop exits.
    window.connect_close_request(move |_| {
        request();
        glib::Propagation::Stop
    });
    let font = font(&window);
    #[cfg(feature = "activities")]
    let companion = options
        .activities
        .map(|display| glib::spawn_future_local(display.serve(input.clone())));
    let (send, mut frames) = unbounded();
    let system = appearance::current(&window, &options.theme);
    let observer = std::cell::OnceCell::new();
    let mut keyboard = None;
    #[cfg(feature = "commands")]
    let ticket = windows::Ticket::for_port(port.as_ref());
    let drain_on_close = options.drain_on_close || options.settings.is_some();
    let channels = worker::Channels {
        opening: None,
        open_web: Box::new(|url| {
            glib::idle_add_once(move || entry::launch(&url));
        }),
        scale: window.scale_factor(),
        whole: false,
        drain_on_close,
        #[cfg(feature = "event-streams")]
        streams: options.streams,
        settings: options.settings,
        seen: appearance::Seen {
            system,
            ..Default::default()
        },
        #[cfg(feature = "orientation")]
        turns: Some(turn::Door::new(&window, &input)),
        #[cfg(not(feature = "orientation"))]
        turns: None,
        entry: options.entry,
        #[cfg(feature = "commands")]
        commands: commands.is_some(),
        #[cfg(feature = "commands")]
        port,
        #[cfg(feature = "app-code")]
        platform_main: Some(gtk_platform_main(&window)),
        input: input.clone(),
        events,
        frames: send.clone(),
        #[cfg(feature = "sounds")]
        speaker: Default::default(),
    };
    let worker = thread::spawn(move || {
        if let Err(e) = launch(font, channels) {
            let _ = send.unbounded_send(Err(e));
        }
    });
    let mounted = ground.downgrade();
    #[cfg_attr(not(any(feature = "reader", feature = "surfaces")), allow(unused_mut))]
    let mut mounts = native::Mounts::default();
    #[cfg(feature = "surfaces")]
    {
        mounts.surfaces = options.surfaces;
    }
    #[cfg(feature = "reader")]
    {
        mounts.pages = options.pages;
    }
    let groups = groups::Keys::attach(&window, &root, input.clone());
    let motion = options.motion.map(|install| {
        let ends = options.motion_ends.then(|| input.clone());
        install(&window, groups.groups.clone(), ends)
    });
    #[cfg(feature = "uniform")]
    let player = motion.as_ref().map(|motion| motion.plays());
    let mut state = WindowState {
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        projected,
        #[cfg(feature = "commands")]
        workspace,
        #[cfg(feature = "commands")]
        unshown: Default::default(),
        #[cfg(feature = "tray")]
        tray,
        #[cfg(feature = "transfers")]
        transfers: drag::Controller::new(&root, input.clone(), options.drag),
        #[cfg(feature = "commands")]
        commands,
        gesture: options.gesture,
        motion,
        reorder: options
            .reorder
            .then(|| reorder::install(&root, input.clone())),
        receipt: Rc::default(),
        url: String::new(),
        name,
        window: window.clone(),
        ground,
        #[cfg(feature = "uniform")]
        stages: uniform::Stages::new(stage, player),
        #[cfg(feature = "world-trial")]
        game_output,
        fixed,
        pins: scroll::Pins::watch(&scroll),
        layers: layers::Display::new(
            &root,
            &window,
            input.clone(),
            options.hint_delays,
            editors.clone(),
        ),
        editors,
        groups,
        body: scroll,
        #[cfg(feature = "custom-sidebar")]
        sidebar,
        card,
        page_ink: Default::default(),
        card_background: native::Background::default(),
        veil: Default::default(),
        mounts,
        return_to: None,
        back,
        visit,
        serial: Rc::default(),
        widgets: HashMap::new(),
        spare: None,
        parked: Widgets::new(),
        details: Default::default(),
        actions: Default::default(),
        active: Default::default(),
        sources: raster::Sources::default(),
        #[cfg(feature = "providers")]
        views: options.views,
        input,
    };
    #[cfg(feature = "world-trial")]
    if game.is_some() {
        if cfg!(feature = "plant-trial") {
            window.set_default_size(1000, 840);
        } else {
            window.set_default_size(540, 780);
        }
        world::install(
            &window,
            &overlay,
            &state.fixed,
            state.ground.upcast_ref(),
            state.receipt.clone(),
            state.input.clone(),
        );
    }
    #[cfg(feature = "sends")]
    let warning = options.notices.map(|mut notices| {
        let parent = window.clone();
        let input = state.input.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Some(notice) = notices.next().await {
                let alert = gtk4::AlertDialog::builder()
                    .message("Submission outcome unknown")
                    .detail(notice.detail)
                    .buttons(["I understand"])
                    .build();
                #[cfg(feature = "tray")]
                parent.set_visible(true);
                if alert.choose_future(Some(&parent)).await == Ok(0) {
                    let _ = notice.acknowledge.send(());
                }
                drop(notice.acknowledge);
                let _ = input.send(Action::Wake);
            }
        })
    });
    #[cfg(feature = "providers")]
    let mut presentation = Box::pin(editor::serve(options.editors, &window, state.card.clone()));
    #[cfg(feature = "notifications")]
    if let Some(clicks) = &options.reminders {
        clicks.launch(&window);
    }
    #[cfg(feature = "uniform")]
    state.stages.prefer_vulkan();
    #[cfg(feature = "tray")]
    let hidden = state.tray.as_ref().is_some_and(|tray| {
        tray.open_hidden(|width, height| {
            #[cfg(feature = "custom-sidebar")]
            if state.sidebar.is_some() {
                sidebar::foretell(&state.input);
            }
            let _ = state.input.send(Action::Size(width, height));
        })
    });
    #[cfg(not(feature = "tray"))]
    let hidden = false;
    if !hidden {
        window.present();
    }
    let receipt_tx = state.input.clone();
    #[cfg(feature = "signed-live")]
    let clock_display = display.clone();
    let clock = window.frame_clock().unwrap();
    clock.connect_paint(|clock| native::mark_paint(clock, false));
    clock.connect_after_paint(move |frame_clock| {
        let Some(ground) = mounted.upgrade() else {
            return;
        };
        let clock = ground.imp();
        if clock.drawn.replace(false) {
            #[cfg(feature = "origin")]
            if !clock.can_present() {
                clock.pending.take();
                return;
            }
            // Scroll only once GTK has allocated the target in this revision.
            native::aim::run(clock.aim.take());
            #[cfg(feature = "signed-live")]
            if clock_display.is_some() && !ground.is_mapped() {
                return;
            }
            if let Some(receipt) = clock.pending.take() {
                native::mark_paint(frame_clock, true);
                #[cfg(feature = "signed-live")]
                if let Some(display) = &clock_display {
                    display.painted(&ground, &receipt_tx, receipt);
                }
                #[cfg(feature = "signed-updates")]
                if ground.is_mapped() {
                    if let Some((witness, close)) = first.take() {
                        witness.painted(&ground, close);
                    }
                }
                let _ = receipt_tx.send(Action::Presented(receipt));
                if !clock.first.replace(true) && dev {
                    println!("ready")
                }
            }
        }
    });
    #[cfg(feature = "origin")]
    let mut dismissed = None;
    #[cfg(feature = "notifications")]
    let (mut reminders, mut hearing) = (options.reminders, None);
    let mut result = loop {
        let next = select(closed.next(), frames.next());
        #[cfg(feature = "providers")]
        let event = match select(next, presentation.as_mut()).await {
            Either::Left((event, _)) => event,
            Either::Right(_) => break Ok(()),
        };
        #[cfg(not(feature = "providers"))]
        let event = next.await;
        #[cfg(feature = "origin")]
        if let Either::Right((
            Some(Ok(Frame {
                refusal: Some(prompt),
                ..
            })),
            closing,
        )) = event
        {
            #[cfg(feature = "tray")]
            window.set_visible(true);
            let choice = prompt.retry(&window, closing);
            if !state.ground.imp().retry_opening(choice).await {
                dismissed = Some(prompt.message);
                break Ok(());
            }
            let _ = state.input.send(Action::Retry(prompt.id));
            continue;
        }
        #[cfg(feature = "tray")]
        if let Either::Right((
            Some(Ok(Frame {
                asked: Some(ask), ..
            })),
            _,
        )) = &event
        {
            tray::ask(state.tray.as_ref(), *ask);
            continue;
        }
        #[cfg(feature = "signed-live")]
        let event = match event {
            Either::Right((
                Some(Ok(Frame {
                    fonts: Some(change),
                    ..
                })),
                _,
            )) => {
                change.run();
                continue;
            }
            event => event,
        };
        let event = match event {
            Either::Right((Some(Ok(Frame { motions, .. })), _)) if !motions.is_empty() => {
                if let Some(motion) = &state.motion {
                    motion.follow(motions);
                }
                continue;
            }
            event => event,
        };
        if matches!(&event, Either::Right((Some(Ok(frame)), _)) if frame.closes) {
            #[cfg(feature = "tray")]
            if let Some(tray) = &state.tray {
                tray.release();
            }
            options.before_unload.set(false);
            window.close();
            continue;
        }
        #[cfg(feature = "app-code")]
        if matches!(&event, Either::Right((Some(Ok(frame)), _)) if frame.stream_frame) {
            worker::schedule_stream_frame(&window, &state.input);
            continue;
        }
        #[cfg(feature = "commands")]
        let event = match event {
            Either::Right((
                Some(Ok(Frame {
                    ranges: Some(ask), ..
                })),
                _,
            )) => {
                ask.answer(&state.widgets);
                continue;
            }
            event => event,
        };
        #[cfg(feature = "surfaces")]
        let event = match event {
            Either::Right((Some(Ok(Frame { drawn, .. })), _)) if !drawn.is_empty() => {
                state.mounts.surfaces.pass(drawn);
                continue;
            }
            event => event,
        };
        // The worker needs its viewport before it can accept preference changes.
        let keys = if let Either::Right((Some(Ok(frame)), _)) = &event {
            #[cfg(feature = "notifications")]
            if let Some(clicks) = reminders.take() {
                hearing = Some(clicks.join(&window, state.input.clone()));
            }
            let (watch, screen) = observer.get_or_init(|| {
                let watch = appearance::Watch::start(&window, &state.input, &options.theme, system);
                let editors = state.editors.clone();
                let screen = screen::Screen::follow(&window, editors, state.input.clone());
                (watch, screen)
            });
            if let Some(full) = frame.fill {
                screen.fill(full);
                continue;
            }
            watch.pin(frame.pin);
            let listen = keyboard.is_some() || frame.watch_keys == Some(true);
            // A drawing observes the field directly in projected.watch.
            #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
            let listen = listen && options.canvas_exit.is_none();
            listen.then(|| (keydown::Mount::read(frame), &screen.escape))
        } else {
            None
        };
        match event {
            Either::Left((reason, _)) => break reason.unwrap_or(Ok(())),
            #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
            Either::Right((Some(Ok(frame)), _)) if frame.reload => {
                if let Some(exit) = &options.canvas_exit {
                    exit.set(canvas::Exit::Reload);
                }
                break Ok(());
            }
            #[cfg(feature = "signed-live")]
            Either::Right((Some(Ok(frame)), _)) if display.is_some() => {
                if let Some(display) = &display {
                    if !display.present(frame, &mut state) {
                        continue;
                    }
                }
            }
            #[cfg(feature = "commands")]
            Either::Right((None, _)) if ticket.retired() => break Ok(()),
            #[cfg(feature = "commands")]
            Either::Right((Some(Ok(frame)), _)) if !ticket.accepts(frame.epoch) => continue,
            #[cfg(feature = "commands")]
            Either::Right((Some(Ok(frame)), _)) if ticket.mounted(frame.epoch) => {
                if let Err(e) = state.present(frame) {
                    break Err(e);
                }
                window.present();
            }
            Either::Right((Some(page), _)) => {
                if let Err(error) = page.and_then(|frame| state.present(frame)) {
                    break Err(error);
                }
            }
            Either::Right((None, _)) => break Err("desktop worker closed".to_string()),
        }
        if let Some((keys, escape)) = keys {
            keys.apply(&state, &mut keyboard, escape);
        }
    };
    drop(keyboard);
    // The app no longer answers its icon or a later launch.
    #[cfg(feature = "tray")]
    drop(state.tray.take());
    #[cfg(feature = "notifications")]
    drop((reminders, hearing));
    if let Some(parent) = parent {
        parent.destroy();
    }
    #[cfg(feature = "providers")]
    drop(presentation);
    #[cfg(feature = "sends")]
    if let Some(task) = warning {
        task.abort();
    }
    state.receipt.set(Receipt::default());
    #[cfg(feature = "origin")]
    state.ground.imp().stop_opening();
    state.mounts.finish_edit();
    let _ = state.input.send(Action::End);
    state.ground.imp().pending.take();
    gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&Widget>);
    if drain_on_close {
        window.set_sensitive(false);
        // The sender lives until the writer has drained, regardless of display receipts.
        while let Some(page) = frames.next().await {
            if let Err(error) = page {
                result = Err(error);
            }
        }
        #[cfg(feature = "commands")]
        let retired = ticket.retired();
        #[cfg(not(feature = "commands"))]
        let retired = false;
        if let Err(error) = &result {
            if !retired && (!dev || state.ground.imp().first.get()) {
                window.set_sensitive(true);
                #[cfg(feature = "tray")]
                window.set_visible(true);
                let alert = gtk4::AlertDialog::builder()
                    .message(failure_title)
                    .detail(error)
                    .buttons(["Close"])
                    .build();
                let _ = alert.choose_future(Some(&window)).await;
            }
        }
    }
    #[cfg(feature = "activities")]
    if let Some(task) = companion {
        task.abort();
    }
    native::destroy(&window).await;
    drop(frames);
    #[cfg(feature = "signed-live")]
    if display.as_ref().is_some_and(|d| d.expired()) {
        return result;
    }
    worker.join().map_err(|_| "desktop worker failed")?;
    #[cfg(feature = "origin")]
    if let Some(message) = dismissed {
        return Err(message);
    }
    result
}
