//! A Wayland window presents Exact's painted frames through a compositor
//! surface. Winit waits for compositor input, keyboard repeats and presenter work.
//!
//! Under `host.linux.window.keepRunning` (LLP 1133.025, 2026-12-02), closing or
//! calling `hideWindow()` destroys the Wayland surface while keeping the
//! [`Session`] and event loop running; bare `focus()`, a status item action, or
//! a second launch over `org.freedesktop.Application` recreates the surface and
//! passes any `xdg_activation_v1` token.

mod accessibility;
mod activate;
mod caret;
mod drop;
mod input;
mod instance;
mod signals;
mod spec;
mod tray;
mod tray_wire;

use crate::event_loop::LocalPlan;
use exact_painted::app::{boot_presenter, Config, LaunchArgument};
use exact_painted::desktop::WindowSettings;
use exact_painted::presenter::top::StatusMenuAction;
use exact_painted::presenter::{wall_since, Presenter};
use exact_painted::window_title::WindowTitle;
use exact_runner::DataSource;
use smithay_client_toolkit::reexports::client::backend::ObjectData;
use std::cell::Cell;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::window::{Theme, Window, WindowId};

pub(super) fn run<D: DataSource + Default>(config: &mut Config, started: Instant) -> i32 {
    // Consume and clear XDG_ACTIVATION_TOKEN before booting data crates or child processes.
    let startup_token = spec::take_startup_activation_token();
    let receipt: serde_json::Value = serde_json::from_str(&config.compat).unwrap_or_default();
    let app_id = receipt["inputs"]["app"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(exact_painted::frames::app_name);
    let app_name = receipt["embedded"]["displayName"]
        .as_str()
        .filter(|name| !name.is_empty())
        .unwrap_or(&app_id)
        .to_owned();
    let window_spec = spec::WindowSpec::from_receipt(&receipt);
    let exact_size_set = std::env::var_os("EXACT_SIZE").is_some_and(|v| !v.is_empty());
    let initial_size = window_spec.initial_size(config.size, exact_size_set);
    config.size = initial_size;

    let events = match EventLoop::<Event>::with_user_event().build() {
        Ok(events) => events,
        Err(error) => {
            eprintln!("exact: Wayland: {error}");
            return 1;
        }
    };

    let single_instance = if window_spec.keep_running
        && !config.agent
        && std::env::var_os("EXACT_AGENT_WINDOW_READY").is_none()
    {
        match instance::claim(
            &app_id,
            config.handoff_uris(),
            startup_token.clone(),
            events.create_proxy(),
        ) {
            instance::ClaimOutcome::Primary(guard) => Some(guard),
            instance::ClaimOutcome::HandedOff => return 0,
            instance::ClaimOutcome::Busy => return 1,
            instance::ClaimOutcome::NoBus => None,
        }
    } else {
        None
    };

    let quit = events.create_proxy();
    let _signals = match signals::Signals::install(move || {
        let _ = quit.send_event(Event::Quit);
    }) {
        Ok(signals) => signals,
        Err(error) => {
            eprintln!("exact: Wayland: termination signals: {error}");
            return 1;
        }
    };

    let mut app = App::<D> {
        proxy: events.create_proxy(),
        local_plan: config.dev_plan.as_deref().map(LocalPlan::new),
        config,
        started,
        app_id,
        app_name,
        spec: window_spec,
        startup_token,
        lifecycle: spec::LifecycleState::new(window_spec.keep_running, initial_size),
        session: None,
        view: None,
        tray: None,
        _instance: single_instance,
        settings: WindowSettings::default(),
        error: None,
        closed: Rc::new(Cell::new(false)),
    };
    let result = app.run(events);
    // Release tray, window surface, and single-instance registration while finishing presenter teardown.
    app.tray = None;
    app.drop_view_without_hiding();
    if let Some(mut presenter) = app.session.take().map(|session| session.presenter) {
        use exact_painted::teardown::{finish, EXIT_BOUND};
        finish(&mut presenter, EXIT_BOUND);
    }
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("exact: Wayland: {error}");
            1
        }
    }
}

enum Event {
    Wake,
    Quit,
    Hide,
    Focus,
    Settings(WindowSettings),
    Access(accesskit_winit::Event),
    Drag(drop::Heard),
    TrayActivationToken(String),
    TrayActivate {
        node: u32,
    },
    TrayMenuInvoke {
        node: u32,
        action: StatusMenuAction,
    },
    TrayJournal(String),
    InstanceActivate {
        token: Option<String>,
        arguments: Vec<LaunchArgument>,
    },
}

struct App<'a, D: DataSource> {
    proxy: EventLoopProxy<Event>,
    config: &'a mut Config,
    local_plan: Option<LocalPlan>,
    started: Instant,
    app_id: String,
    app_name: String,
    spec: spec::WindowSpec,
    startup_token: Option<String>,
    lifecycle: spec::LifecycleState<WindowId>,
    session: Option<Session<D>>,
    view: Option<SurfaceView>,
    tray: Option<tray::TrayHost>,
    _instance: Option<instance::SingleInstance>,
    settings: WindowSettings,
    error: Option<String>,
    closed: Rc<Cell<bool>>,
}

/// Presenter state that persists across Wayland surface hide/recreate cycles.
struct Session<D: DataSource> {
    presenter: Presenter<D>,
    title: WindowTitle,
    caret: caret::Blink,
    presented: bool,
}

/// Active Wayland window surface and its display-bound helpers.
struct SurfaceView {
    access: accessibility::Access,
    output_surface: Option<Arc<dyn ObjectData>>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    window: Rc<Window>,
    drops: Option<drop::Drops>,
    input: input::Input,
    extent: (u32, u32, f32),
    focused: bool,
}

impl<D: DataSource + Default> App<'_, D> {
    fn run(&mut self, events: EventLoop<Event>) -> Result<(), String> {
        let proxy = events.create_proxy();
        let settings = exact_painted::desktop::watch_window_settings(move |settings| {
            let _ = proxy.send_event(Event::Settings(settings));
        });
        self.settings = settings.as_ref().map(|s| s.initial).unwrap_or_default();
        let wake = events.create_proxy();
        exact_painted::set_event_waker(Some(Arc::new(move || {
            let _ = wake.send_event(Event::Wake);
        })));
        let result = events.run_app(self);
        exact_painted::set_event_waker(None);
        result.map_err(|error| error.to_string())?;
        self.error.take().map_or(Ok(()), Err)
    }

    fn create_surface(
        &self,
        events: &ActiveEventLoop,
        size: (f32, f32),
        title: &str,
        activation_token: Option<String>,
    ) -> Result<SurfaceView, String> {
        let dark = self.settings.dark;
        let mut attrs = Window::default_attributes()
            .with_visible(false)
            .with_name(self.app_id.clone(), "")
            .with_title(title)
            .with_theme(dark.map(theme))
            .with_inner_size(LogicalSize::new(size.0, size.1));
        if let Some((min_w, min_h)) = self.spec.min_size() {
            attrs = attrs.with_min_inner_size(LogicalSize::new(min_w, min_h));
        }
        attrs = activate::apply_creation_token(attrs, activation_token);
        let window = Rc::new(
            events
                .create_window(attrs)
                .map_err(|error| error.to_string())?,
        );
        let access = accessibility::Access::new(events, &window, self.proxy.clone());
        window.set_visible(true);
        let context =
            softbuffer::Context::new(window.clone()).map_err(|error| error.to_string())?;
        let surface = softbuffer::Surface::new(&context, window.clone())
            .map_err(|error| error.to_string())?;
        let phys = window.inner_size();
        let scale = window.scale_factor() as f32;
        let output_surface = crate::rotation::surface_data(&window);
        let drops = drop::Drops::new(&window, self.proxy.clone());
        let mut input = input::Input::default();
        if let Some(drops) = drops.as_ref() {
            input.listen(drops.held());
        }
        window.request_redraw();
        Ok(SurfaceView {
            access,
            output_surface,
            surface,
            window,
            drops,
            input,
            extent: (phys.width, phys.height, scale),
            focused: false,
        })
    }

    fn boot(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let token = self.startup_token.take();
        let view = self.create_surface(events, self.config.size, &self.app_name, token)?;
        let (width, height, scale) = view.extent;
        self.config.scale = scale;
        self.config.clock_started = Some(self.started);
        let defaults = self.config.preferences;
        let dark = self.settings.dark;
        self.config
            .preferences
            .get_or_insert_with(Default::default)
            .orientation = crate::rotation::screen(&view.window, view.output_surface.as_deref());
        if let Some(dark) = dark {
            self.config
                .preferences
                .get_or_insert_with(Default::default)
                .dark = dark;
        }
        if self.settings.reduced_motion {
            self.config
                .preferences
                .get_or_insert_with(Default::default)
                .reduced_motion = true;
        }
        exact_runner::page::set_awaits_present(true);
        self.config.mark_the_persons_acts();
        let boot = boot_presenter::<D>(self.config, (width as f32 / scale, height as f32 / scale));
        self.config.preferences = defaults;
        let (mut presenter, warning) = boot?;
        warn(warning);
        presenter.presents_pictures(true);
        presenter.set_live_clock(Some(wall_since(self.started)));
        presenter.set_system_scheme(dark.unwrap_or_else(|| defaults.unwrap_or_default().dark));
        presenter.refuse_window_fullscreen();
        warn(spec::apply_initial_desktop_page(&mut presenter));

        let closed = self.closed.clone();
        let close_wake = self.proxy.clone();
        presenter.set_window_closer(move || {
            closed.set(true);
            let _ = close_wake.send_event(Event::Wake);
        });
        let hide_proxy = self.proxy.clone();
        presenter.set_window_hider(move || {
            let _ = hide_proxy.send_event(Event::Hide);
        });
        let focus_proxy = self.proxy.clone();
        presenter.set_window_focuser(move || {
            let _ = focus_proxy.send_event(Event::Focus);
        });
        if let Some(drops) = view.drops.as_ref() {
            presenter.set_lifter(drops.lifter());
        }
        if !self.config.agent {
            presenter.place_status_items();
            let mut tray = tray::TrayHost::new(
                self.app_id.clone(),
                self.app_name.clone(),
                self.proxy.clone(),
            );
            tray.sync(&mut presenter, self.dark_panel());
            self.tray = Some(tray);
        }
        self.session = Some(Session {
            presenter,
            title: WindowTitle::default(),
            caret: caret::Blink::default(),
            presented: false,
        });
        self.view = Some(view);
        Ok(())
    }

    fn dark_panel(&self) -> bool {
        self.settings.dark.unwrap_or(true)
    }

    /// Release the Wayland surface and drag thread without changing page visibility
    /// (used during final teardown).
    fn drop_view_without_hiding(&mut self) {
        if let Some(mut view) = self.view.take() {
            if let Some(session) = self.session.as_mut() {
                session.presenter.set_lifter(None);
            }
            view.drops = None;
        }
    }

    /// Destroy the Wayland surface under `keepRunning` while keeping the session alive.
    fn hide_window(&mut self) {
        let Some(mut view) = self.view.take() else {
            return;
        };
        let window_id = view.window.id();
        let size = view.window.inner_size();
        let scale = view.window.scale_factor() as f32;
        let logical = if scale > 0.0 {
            (size.width as f32 / scale, size.height as f32 / scale)
        } else {
            (0.0, 0.0)
        };
        if let Some(session) = self.session.as_mut() {
            session.presenter.set_lifter(None);
        }
        view.drops = None;
        drop(view);

        self.lifecycle.mark_hidden(window_id, logical);
        if let Some(session) = self.session.as_mut() {
            let now = self.started.elapsed().as_secs_f64() * 1000.0;
            session
                .caret
                .update(&mut session.presenter, false, self.settings.cursor, now);
            warn(spec::apply_hide_page(&mut session.presenter));
        }
    }

    /// Recreate a hidden window or raise an already-mapped window using any pending
    /// Wayland activation token.
    fn bring_forward(&mut self, events: &ActiveEventLoop) {
        let token = self.lifecycle.pending_token.take(Instant::now());
        if let Some(view) = self.view.as_ref() {
            activate::activate_existing_window(&view.window, token);
            view.window.request_redraw();
            return;
        }
        let Some(caption) = self
            .session
            .as_ref()
            .map(|session| session.title.caption(&self.app_name).to_owned())
        else {
            return;
        };
        let size = self.lifecycle.reopen_size(self.config.size);
        let view = match self.create_surface(events, size, &caption, token) {
            Ok(view) => view,
            Err(error) => {
                self.error = Some(error);
                self.end(events);
                return;
            }
        };
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Some(drops) = view.drops.as_ref() {
            session.presenter.set_lifter(drops.lifter());
        }
        let orientation = crate::rotation::screen(&view.window, view.output_surface.as_deref());
        let mut prefs = session.presenter.host().runner().viewport().preferences;
        if prefs.orientation != orientation {
            prefs.orientation = orientation;
            warn(session.presenter.set_preferences(prefs));
        }
        self.lifecycle.mark_shown();
        warn(spec::apply_show_page(&mut session.presenter, false));
        self.view = Some(view);
    }

    /// End the app once, tearing down tray + surface before exiting the loop.
    fn end(&mut self, events: &ActiveEventLoop) {
        if !self.lifecycle.begin_end() {
            return;
        }
        self.tray = None;
        self.drop_view_without_hiding();
        events.exit();
    }

    /// Handle a pending tray `Quit`: asks `beforeunload`, showing the hidden window
    /// if a handler vetoes quit.
    fn handle_status_exit(&mut self, events: &ActiveEventLoop, now: f64) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        if !session.presenter.take_status_exit() {
            return false;
        }
        warn(session.presenter.advance(now));
        let host_now = session.presenter.host().now();
        if session.presenter.before_unload(host_now) {
            self.lifecycle.mark_closing();
            self.end(events);
            return true;
        }
        self.bring_forward(events);
        false
    }

    fn deliver_instance_arguments(&mut self, arguments: Vec<LaunchArgument>, now: f64) {
        if arguments.is_empty() {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        warn(session.presenter.advance(now));
        let host_now = session.presenter.host().now();
        for argument in arguments {
            match argument {
                LaunchArgument::Document(path) => session.presenter.open_document_when_active(path),
                LaunchArgument::Location(href) => {
                    if let Some(refused) = session.presenter.open_location(&href, host_now) {
                        session.presenter.host_mut().log(refused);
                    }
                }
            }
        }
    }
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme::Dark
    } else {
        Theme::Light
    }
}

impl<D: DataSource + Default> ApplicationHandler<Event> for App<'_, D> {
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if events.exiting() || self.lifecycle.ended {
            return;
        }
        let dark_panel = self.dark_panel();
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let at = Instant::now();
        let now = at.duration_since(self.started).as_secs_f64() * 1000.0;

        if let Some(view) = self.view.as_mut() {
            let orientation = crate::rotation::screen(&view.window, view.output_surface.as_deref());
            let mut prefs = session.presenter.host().runner().viewport().preferences;
            if prefs.orientation != orientation {
                prefs.orientation = orientation;
                warn(session.presenter.set_preferences(prefs));
            }
            view.input.finish_ime_events(&mut session.presenter);
        }

        let hidden = self.lifecycle.hidden;
        debug_assert_eq!(hidden, self.view.is_none());
        let generation_before = session.presenter.host().runner().generation();
        session.turn(now, hidden);
        let mut replaced_while_hidden =
            hidden && session.presenter.host().runner().generation() != generation_before;

        if let Some(view) = self.view.as_mut() {
            if let Some(drops) = view.drops.as_mut() {
                drops.turn(&mut session.presenter);
            }
            if session.title.update(session.presenter.host().runner()) {
                let caption = session.title.caption(&self.app_name);
                view.window.set_title(caption);
                view.access
                    .sync(&mut session.presenter, &view.window, caption);
            }
        } else {
            // Keep cached title up to date while hidden so reopening opens with it.
            session.title.update(session.presenter.host().runner());
        }

        if let Some(tray) = self.tray.as_mut() {
            tray.sync(&mut session.presenter, dark_panel);
        }

        if self.handle_status_exit(events, now) {
            return;
        }
        if self.closed.get() {
            self.lifecycle.mark_closing();
            self.end(events);
            return;
        }

        let Some(session) = self.session.as_mut() else {
            return;
        };
        let hidden = self.lifecycle.hidden;
        debug_assert_eq!(hidden, self.view.is_none());
        if self.local_plan.as_mut().is_some_and(|plan| {
            spec::poll_local_plan(plan, &mut session.presenter, hidden, D::default)
        }) {
            session.title.update(session.presenter.host().runner());
            if let Some(tray) = self.tray.as_mut() {
                tray.sync(&mut session.presenter, dark_panel);
            }
            replaced_while_hidden = true;
        }
        if hidden && replaced_while_hidden {
            // A local replacement needs the next hidden turn's first-pixel probe.
            // A replacement activated this turn may already have queued more work.
            let _ = self.proxy.send_event(Event::Wake);
        }

        let mut wait = session.presenter.turn_due_ms(now);
        if let Some(view) = self.view.as_mut() {
            view.input.update_ime(&mut session.presenter, &view.window);
            let caret = session.caret.update(
                &mut session.presenter,
                view.input.active(),
                self.settings.cursor,
                now,
            );
            if caret == caret::Next::Frame
                || session.presenter.dirty()
                || session.presenter.wants_frames()
                || session.presenter.needs_animation_frame()
            {
                view.window.request_redraw();
            }
            if let caret::Next::At(at_ms) = caret {
                let delay = (at_ms - now).max(0.0);
                wait = Some(wait.unwrap_or(delay).min(delay));
            }
        }
        if self.local_plan.is_some() {
            wait = Some(wait.unwrap_or(100.0).min(100.0));
        }
        let deadline =
            wait.and_then(|ms| at.checked_add(Duration::try_from_secs_f64(ms / 1000.0).ok()?));
        events.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        if events.exiting() || self.lifecycle.ended {
            return;
        }
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        let settings = match event {
            Event::Wake => return,
            Event::Quit => {
                self.lifecycle.mark_closing();
                self.end(events);
                return;
            }
            Event::Hide => {
                match self.lifecycle.on_hide_window() {
                    spec::HideAction::Hide => self.hide_window(),
                    spec::HideAction::AlreadyHidden => {}
                    spec::HideAction::Refused(reason) => {
                        if let Some(session) = self.session.as_mut() {
                            session.presenter.host_mut().log(reason);
                        }
                    }
                }
                return;
            }
            Event::Focus => {
                self.bring_forward(events);
                return;
            }
            Event::TrayActivationToken(token) => {
                self.lifecycle.pending_token.store(&token, Instant::now());
                return;
            }
            Event::TrayActivate { node } => {
                let can_press = self
                    .tray
                    .as_ref()
                    .and_then(|tray| tray.item(node))
                    .is_some_and(|item| !item.disabled && item.press);
                if can_press {
                    if let Some(session) = self.session.as_mut() {
                        warn(session.presenter.advance(now));
                        let host_now = session.presenter.host().now();
                        session.presenter.status_press(node, host_now);
                    }
                }
                return;
            }
            Event::TrayMenuInvoke { node, action } => {
                if let Some(session) = self.session.as_mut() {
                    warn(session.presenter.advance(now));
                    let host_now = session.presenter.host().now();
                    session.presenter.status_menu_invoke(node, action, host_now);
                }
                self.handle_status_exit(events, now);
                return;
            }
            Event::TrayJournal(message) => {
                if let Some(session) = self.session.as_mut() {
                    session.presenter.host_mut().log(message);
                }
                return;
            }
            Event::InstanceActivate { token, arguments } => {
                if let Some(token) = token {
                    self.lifecycle.pending_token.store(&token, Instant::now());
                }
                self.bring_forward(events);
                if !self.lifecycle.ended {
                    debug_assert!(!self.lifecycle.hidden);
                    self.deliver_instance_arguments(arguments, now);
                }
                return;
            }
            Event::Access(event) => {
                if let (Some(session), Some(view)) = (
                    self.session.as_mut(),
                    self.view
                        .as_mut()
                        .filter(|v| v.window.id() == event.window_id),
                ) {
                    view.access.event(
                        &mut session.presenter,
                        &view.window,
                        session.title.caption(&self.app_name),
                        event.window_event,
                    );
                }
                return;
            }
            Event::Drag(heard) => {
                if let (Some(session), Some(view)) = (self.session.as_mut(), self.view.as_mut()) {
                    let heard = match heard {
                        drop::Heard::Pointer {
                            seat,
                            pointed,
                            modifiers,
                        } => {
                            if matches!(pointed, drop::Pointed::Button { pressed: true, .. }) {
                                session.caret.restart(now);
                            }
                            warn(session.presenter.advance(now));
                            let host_now = session.presenter.host().now();
                            view.input.pointed(
                                &mut session.presenter,
                                &view.window,
                                seat,
                                pointed,
                                modifiers,
                                host_now,
                            )
                        }
                        drop::Heard::Gone => {
                            session.presenter.set_lifter(None);
                            if let Some(drops) = view.drops.as_mut() {
                                drops.gone(&mut session.presenter);
                            }
                            let host_now = session.presenter.host().now();
                            view.input.unlisten(&mut session.presenter, host_now)
                        }
                        drop::Heard::Ended(press) => {
                            let host_now = session.presenter.host().now();
                            view.input.ended(&mut session.presenter, press, host_now)
                        }
                        heard => {
                            if let Some(drops) = view.drops.as_mut() {
                                drops.heard(&mut session.presenter, heard);
                            }
                            Ok(())
                        }
                    };
                    if let Err(error) = heard {
                        eprintln!("exact: {error}");
                    }
                    if let Some(drops) = view.drops.as_mut() {
                        drops.flush();
                    }
                    if session.presenter.dirty() {
                        view.window.request_redraw();
                    }
                }
                return;
            }
            Event::Settings(settings) => settings,
        };

        let previous = std::mem::replace(&mut self.settings, settings);
        if let Some(session) = self.session.as_mut() {
            if settings.cursor != previous.cursor {
                session.caret.restart(now);
            }
            let dark = settings.dark;
            let motion = settings.reduced_motion != previous.reduced_motion;
            if previous.dark == dark && !motion {
                return;
            }
            if let Some(view) = self.view.as_ref() {
                view.window.set_theme(dark.map(theme));
            }
            let mut preferences = session.presenter.host().runner().viewport().preferences;
            preferences.dark =
                dark.unwrap_or_else(|| self.config.preferences.unwrap_or_default().dark);
            if motion {
                preferences.reduced_motion = settings.reduced_motion;
            }
            session.presenter.set_system_scheme(preferences.dark);
            warn(session.presenter.set_preferences(preferences));
            if let Some(view) = self.view.as_ref() {
                view.window.request_redraw();
            }
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // The drag thread reads the display, which the event loop disconnects as it ends.
        self.tray = None;
        self.drop_view_without_hiding();
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        if events.exiting() || self.lifecycle.ended {
            return;
        }
        if self.session.is_none() {
            if let Err(error) = self.boot(events) {
                self.error = Some(error);
                self.end(events);
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if events.exiting() || self.lifecycle.ended {
            return;
        }
        if matches!(event, WindowEvent::Destroyed) {
            if self.lifecycle.on_window_destroyed(id) {
                self.end(events);
            }
            return;
        }
        let (Some(session), Some(view)) = (
            self.session.as_mut(),
            self.view.as_mut().filter(|view| view.window.id() == id),
        ) else {
            return;
        };
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        view.access.adapter.process_event(&view.window, &event);
        match event {
            WindowEvent::CloseRequested => match self.lifecycle.on_close_requested() {
                spec::CloseAction::Hide => self.hide_window(),
                spec::CloseAction::Exit => self.end(events),
                spec::CloseAction::AskBeforeUnload => {
                    warn(session.presenter.advance(now));
                    if session
                        .presenter
                        .before_unload(session.presenter.host().now())
                    {
                        self.end(events);
                    } else if let Some(view) = self.view.as_ref() {
                        view.window.request_redraw();
                    }
                }
            },
            WindowEvent::Destroyed => unreachable!(),
            WindowEvent::RedrawRequested => {
                view.input.finish_ime_events(&mut session.presenter);
                session.caret.update(
                    &mut session.presenter,
                    view.input.active(),
                    self.settings.cursor,
                    now,
                );
                let result = draw_frame(session, view, &self.app_name, self.started);
                if let Err(error) = result {
                    self.error = Some(error);
                    self.end(events);
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                view.window.request_redraw();
            }
            event => {
                session.caret.input(&event, now);
                if let WindowEvent::Focused(focused) = &event {
                    view.focused = *focused;
                    session.presenter.update_foreground(*focused);
                    session.presenter.surface_lifecycle(false, !*focused);
                }
                warn(session.presenter.advance(now));
                let host_now = session.presenter.host().now();
                if let Err(error) =
                    view.input
                        .handle(&mut session.presenter, &view.window, event, host_now)
                {
                    eprintln!("exact: {error}");
                }
                if let Some(drops) = view.drops.as_mut() {
                    drops.flush();
                }
            }
        }
    }
}

impl<D: DataSource + Default> Session<D> {
    fn turn(&mut self, now: f64, hidden: bool) {
        warn(spec::desktop_turn(
            &mut self.presenter,
            now,
            hidden,
            D::default,
        ));
    }
}

fn draw_frame<D: DataSource + Default>(
    session: &mut Session<D>,
    view: &mut SurfaceView,
    app_name: &str,
    started: Instant,
) -> Result<(), String> {
    let now = started.elapsed().as_secs_f64() * 1000.0;
    let size = view.window.inner_size();
    let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
    else {
        return Ok(());
    };
    let scale = view.window.scale_factor() as f32;
    let extent = (size.width, size.height, scale);
    let p = &mut session.presenter;
    if extent != view.extent {
        // A resize of the window is a native change, which renews the budget (LLP 1123 D6)
        let viewport = (size.width as f32 / scale, size.height as f32 / scale);
        warn(p.person_resized(now, viewport, scale));
        view.extent = extent;
    }
    if p.wants_frames() {
        warn(p.follow_local_offset());
        warn(p.animation_frame(now));
    }
    if p.needs_animation_frame() {
        p.tick(now);
    }
    let frame = p.display_frame().ok_or("a frame is already pending")?;
    let pixels = frame.as_ref();
    if (pixels.width(), pixels.height()) != (size.width, size.height) {
        return Err(format!(
            "painted frame is {}x{} for a {}x{} window",
            pixels.width(),
            pixels.height(),
            width,
            height,
        ));
    }
    view.surface
        .resize(width, height)
        .map_err(|error| error.to_string())?;
    let mut buffer = view
        .surface
        .buffer_mut()
        .map_err(|error| error.to_string())?;
    for (out, pixel) in buffer.iter_mut().zip(pixels.data().as_chunks::<4>().0) {
        *out = (u32::from(pixel[0]) << 16) | (u32::from(pixel[1]) << 8) | u32::from(pixel[2]);
    }
    view.window.pre_present_notify();
    buffer.present().map_err(|error| error.to_string())?;
    p.display_complete(&frame);
    warn(p.display_presented(&frame, started.elapsed().as_secs_f64() * 1000.0));
    p.follow_pointer();
    view.access
        .sync(p, &view.window, session.title.caption(app_name));
    if !session.presented {
        session.presented = true;
        p.update_launched();
        println!("exact: Wayland window presented {width}x{height}");
    }
    Ok(())
}

fn warn(warning: Option<String>) {
    if let Some(warning) = warning {
        eprintln!("exact: {warning}");
    }
}
