use super::*;

pub(in crate::desktop) struct Channels {
    pub open_web: Box<dyn Fn(String) + Send>,
    pub opening: Option<exact_core_plan::lists::program::Handoff>,
    pub scale: i32,
    /// The presenter draws every box, so the ground stays one colour.
    pub whole: bool,
    pub drain_on_close: bool,
    #[cfg(feature = "event-streams")]
    pub streams: String,
    pub settings: Option<settings::Store>,
    pub seen: appearance::Seen,
    /// Where to ask how the display is turned. A window without GTK takes no app that reads it.
    pub turns: Option<turn::Door>,
    pub entry: LaunchUrl,
    #[cfg(feature = "commands")]
    pub commands: bool,
    #[cfg(feature = "commands")]
    pub port: Option<windows::Port>,
    #[cfg(feature = "app-code")]
    pub platform_main: Option<crate::app_code::DesktopPlatformMainHook>,
    pub input: Sender<Action>,
    pub events: Receiver<Action>,
    pub frames: UnboundedSender<Result<Frame, String>>,
    #[cfg(feature = "sounds")]
    pub speaker: sound::Speaker,
}

impl Channels {
    /// Follow the turns of the display for an app whose plan reads them, and only then connect to
    /// its server. Call this before the first page opens, so that its first requests know the turn.
    pub fn follow_turns(&mut self, plan: &exact_plan::Plan) {
        if exact_core_plan::plan_reads_orientation(plan) {
            if let Some(door) = self.turns.take() {
                self.seen.turn = door.follow();
            }
        }
    }
}

pub(in crate::desktop) const PIXEL_LIMIT: i32 = 16_777_216;

pub(in crate::desktop) fn dimensions(w: i32, h: i32) -> Result<(u32, u32), String> {
    match w.checked_mul(h) {
        Some(1..=PIXEL_LIMIT) if w > 0 => Ok((w as u32, h as u32)),
        _ => Err("Linux window exceeds the 16 megapixel limit".into()),
    }
}

pub(in crate::desktop) fn work<const MOTION: bool, C: crate::Calls + 'static, H: Http + 'static>(
    plan: exact_plan::Plan,
    reorder: bool,
    catalogue: vector::Catalogue,
    open: impl FnOnce(&exact_plan::Plan) -> Result<(api::Images, C, H), String> + Send + 'static,
) -> impl FnOnce(text::Font, Channels) -> Result<(), String> + Send + 'static {
    move |font, channels| {
        let (images, calls, http) = open(&plan)?;
        work_session::<MOTION, H>(
            plan,
            reorder,
            (calls, http),
            catalogue,
            images,
            font,
            channels,
            #[cfg(feature = "facts")]
            None,
            #[cfg(feature = "activities")]
            None,
        )
    }
}

pub(in crate::desktop) fn work_session<const MOTION: bool, H: Http>(
    plan: exact_plan::Plan,
    reorder: bool,
    (calls, http): (impl crate::Calls, H),
    catalogue: vector::Catalogue,
    images: api::Images,
    font: text::Font,
    mut channels: Channels,
    #[cfg(feature = "facts")] installed: Option<exact_core_plan::host_facts::DeliveryFacts>,
    #[cfg(feature = "activities")] activities: Option<Box<activity::Service>>,
) -> Result<(), String> {
    #[cfg(feature = "app-code")]
    if let Some(hook) = channels.platform_main.take() {
        calls.attach_platform_main(hook);
    }
    #[cfg(feature = "commands")]
    let mut focused = (channels.commands && api::reads_page(&plan)).then_some(false);
    #[cfg(all(not(feature = "commands"), feature = "app-code-life"))]
    let mut focused: Option<bool> = None;
    #[cfg(feature = "commands")]
    let mut early = Vec::new();
    // Resolve fonts and fixed image reductions while GTK opens the window.
    let measure = font.prepare(&plan);
    let images = raster::Opening::prepare(images, &plan, channels.scale);
    #[cfg(feature = "custom-sidebar")]
    let mut initial_sidebar = None;
    let (w, h) = loop {
        match channels.events.recv() {
            Ok(Action::Size(w, h)) => break (w, h),
            #[cfg(feature = "custom-sidebar")]
            Ok(Action::Sidebar(sb)) => initial_sidebar = Some(sb),
            // A sibling may finish a submission before this window maps.
            Ok(Action::Wake) => continue,
            Ok(action @ (Action::Appearance(_) | Action::Screen(_))) => {
                channels.seen.hear(&action);
            }
            #[cfg(any(feature = "commands", feature = "app-code-life"))]
            Ok(Action::Active(value)) => focused = Some(value),
            #[cfg(feature = "commands")]
            Ok(Action::Open(epoch, url)) => early.push((epoch, url)),
            _ => return Ok(()),
        }
    };
    channels.follow_turns(&plan);
    #[cfg(feature = "commands")]
    let ticket = windows::Ticket::for_port(channels.port.as_ref());
    #[cfg(feature = "commands")]
    let start = windows::start(
        channels.port.as_ref(),
        focused,
        channels.entry.url(),
        &channels.input,
    );
    #[cfg(not(feature = "commands"))]
    let start = (
        1,
        channels.entry.url(),
        |_: &mut exact_core_engine::CoreEngine| {},
    );
    let (id, url, attach) = start;
    let start = (id, url, |engine: &mut exact_core_engine::CoreEngine| {
        #[cfg(feature = "uniform")]
        uniform::measure(engine);
        // Attach after installing the store so the engine can share it across windows.
        if let Some(store) = &channels.settings {
            engine.set_root_settings(store.clone());
            if let Some(app) = &store.kept {
                let input = channels.input.clone();
                app.register_window(id, None, move || {
                    let _ = input.send(Action::Wake);
                });
                engine.share_kept(app.clone());
            }
        }
        // The first requests can depend on what the window reports.
        let now = engine.viewport_sample().preferences;
        if let Some(next) = channels.seen.facts().news(now) {
            engine.resize_preferences(next);
        }
        attach(engine);
        // Its window opens from the status item.
        #[cfg(feature = "tray")]
        if channels.entry.at_login() && api::status_item(engine.plan()) {
            let _ = engine.keep_window(false, false, true, 0);
        }
    });
    #[cfg(feature = "wall-clock")]
    let wall = wall::Clock::new(&plan)?;
    let start = (
        start.0,
        start.1,
        |engine: &mut exact_core_engine::CoreEngine| {
            (start.2)(engine);
            #[cfg(feature = "facts")]
            if let Some(facts) = installed {
                engine.set_delivery(facts);
            }
            #[cfg(feature = "wall-clock")]
            if let Some(clock) = &wall {
                clock.boot(engine);
            }
            let hours = channels.seen.system.hours;
            if hours.is_some() {
                language::follow(engine, hours);
            }
            #[cfg(feature = "activities")]
            if activities.is_some() {
                engine.set_activities(true, None);
            }
        },
    );
    let mut interactions = Interactions {
        routed: plan.router.is_some(),
        reorder,
        first: None,
    };
    #[cfg(feature = "clipboard")]
    let links = api::providers::links(&plan);
    #[cfg(not(feature = "clipboard"))]
    let links = api::window_links(&plan);
    #[cfg(all(feature = "providers", feature = "reads"))]
    if let (Some(pictures), Some(files)) = (http.pictures(), &images.inputs.folder) {
        pictures.ask_modules(files.decoder(api::SOURCE_PICTURE));
    }
    let symbol_size = font.row;
    #[cfg(feature = "commands")]
    let Some(turn) = ticket.enter()?
    else {
        return Ok(());
    };
    #[cfg(feature = "app-code-life")]
    let mut calls = calls;
    #[cfg(feature = "app-code-life")]
    {
        #[cfg(feature = "tray")]
        let starts_hidden = channels.entry.at_login() && api::status_item(&plan);
        #[cfg(not(feature = "tray"))]
        let starts_hidden = false;
        if starts_hidden {
            calls.window_active(false);
        } else if let Some(active) = focused {
            calls.window_active(active);
        }
    }
    let mut host: Host<_, H> = Host::start_measured(
        plan,
        start,
        calls,
        http,
        dimensions(w, h)?,
        links,
        Box::new(measure.unwrap_or_else(|| font.measurer())),
    )?;
    #[cfg(feature = "commands")]
    if exact_core_plan::uses_range_frame(host.engine.plan()) {
        let reader = native::ranges::reader(channels.frames.clone());
        host.engine.read_ranges(reader);
    }
    #[cfg(feature = "activities")]
    {
        host.activities = activities;
    }
    #[cfg(feature = "event-streams")]
    host.read_streams(crate::event_streams::Declared {
        rows: std::mem::take(&mut channels.streams),
        interrupt: |_| {},
    });
    host.take_native_aim();
    // GTK may have replaced its requested size while the session opened.
    // Stop at the first other input and never wait for another allocation.
    let mut size = host.size();
    for action in channels.events.try_iter().take(8) {
        match action {
            Action::Size(w, h) => size = dimensions(w, h)?,
            #[cfg(feature = "custom-sidebar")]
            Action::Sidebar(sb) => initial_sidebar = Some(sb),
            action => {
                interactions.first = Some(action);
                break;
            }
        }
    }
    if size != host.size() {
        host.set_viewport(size, 1.)?;
    }
    #[cfg(feature = "custom-sidebar")]
    if let Some(sb) = initial_sidebar {
        host.set_custom_sidebar(Some(sb))?;
    }
    host.settle()?;
    #[cfg(feature = "commands")]
    for (epoch, url) in early {
        let takes = |port: &windows::Port| port.take(epoch, &url);
        if ticket.accepts(epoch) && channels.port.as_ref().is_none_or(takes) {
            host.input(Action::Open(epoch, url))?;
        }
    }
    #[cfg(feature = "wall-clock")]
    let origin = {
        host.wall = wall;
        host.wall
            .as_ref()
            .map_or_else(Instant::now, |clock| clock.poll.origin)
    };
    #[cfg(not(feature = "wall-clock"))]
    let origin = Instant::now();
    #[cfg(feature = "activities")]
    if let Some(service) = host.activities.as_mut() {
        service.origin = origin;
        service.hours = channels.seen.system.hours;
    }
    let clock = move || origin.elapsed().as_secs_f64() * 1000.;
    host.lend_clock(Box::new(clock))?;
    let notify = channels.input.clone();
    host.wake_with(Box::new(move || {
        let _ = notify.send(Action::Wake);
    }));
    // A request can finish between boot and installing the mailbox wake.
    host.settle()?;
    let _ = host.project_positions();
    #[cfg(feature = "commands")]
    drop(turn);
    drive::<MOTION, _>(
        host,
        interactions,
        catalogue,
        images,
        symbol_size,
        origin,
        channels,
        #[cfg(feature = "signed-live")]
        None,
    )
}
