use super::*;

#[cfg(feature = "app-code")]
enum DrawingCalls {
    Queries(crate::live::Queries),
    AppCode(crate::app_code::AppCode),
}

#[cfg(feature = "app-code")]
impl Calls for DrawingCalls {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        match self {
            Self::Queries(q) => q.cancel(key),
            Self::AppCode(c) => c.cancel(key),
        }
    }

    fn call_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        match self {
            Self::Queries(_) => Some(answer),
            Self::AppCode(c) => c.call_bytes(source, args, answer),
        }
    }

    fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: Answer) {
        match self {
            Self::Queries(q) => q.call(source, args, answer),
            Self::AppCode(c) => c.call(source, args, answer),
        }
    }

    fn poll(&mut self) {
        if let Self::AppCode(c) = self {
            c.poll();
        }
    }

    fn poll_frame(&mut self) {
        if let Self::AppCode(c) = self {
            c.poll_frame();
        }
    }

    fn has_pending_latest_streams(&self) -> bool {
        match self {
            Self::Queries(_) => false,
            Self::AppCode(c) => c.has_pending_latest_streams(),
        }
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        if let Self::AppCode(c) = self {
            c.window_active(active);
        }
    }

    fn attach_platform_main(&self, hook: crate::app_code::DesktopPlatformMainHook) {
        if let Self::AppCode(c) = self {
            c.attach_platform_main(hook);
        }
    }
}

pub(super) fn present<D: DrawingSource + Send + 'static, P: Into<Motion> + 'static>(
    ready: Ready,
    data: D,
    scale: BackingScale,
    painter: impl FnOnce() -> Result<Factory, String> + Send + 'static,
    hosts: Hosts<P>,
) -> Result<Exit, String> {
    let Ready {
        images,
        entry,
        #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
        mut witness,
        #[cfg(all(
            feature = "signed-live",
            feature = "signed-network",
            feature = "vulkan-canvas"
        ))]
        active,
        dev,
        name,
        plan,
        hint_delays,
        file,
        drawers,
        providers,
        pages,
        #[cfg(feature = "activity-queries")]
        placements,
        #[cfg(feature = "drawing-activities")]
        installed,
        #[cfg(feature = "drawing-activities")]
        commands,
        #[cfg(feature = "app-code")]
        app_code,
    } = ready;
    let exit = Rc::new(Cell::new(Exit::Closed));
    #[cfg(feature = "activity-queries")]
    let (activities, service) = placements.map(activity::connect).unzip();
    #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
    let cancel = witness.as_ref().map(updates::Witness::cancel_on_close);
    #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
    let probe = witness
        .as_mut()
        .map(|w| w.probe.insert(crate::live::Probe::default()).clone());
    #[cfg(all(
        feature = "signed-live",
        feature = "signed-network",
        feature = "vulkan-canvas"
    ))]
    let live = active
        .as_ref()
        .map(|_| Arc::new(std::sync::atomic::AtomicBool::new(false)));
    #[cfg(all(
        feature = "signed-network",
        feature = "signed-live",
        feature = "vulkan-canvas"
    ))]
    let probe = probe.or_else(|| active.as_ref().map(|_| crate::live::Probe::default()));
    let options = Options {
        #[cfg(all(
            feature = "signed-live",
            feature = "signed-network",
            feature = "vulkan-canvas"
        ))]
        live: live.clone(),
        #[cfg(all(
            feature = "signed-network",
            feature = "signed-live",
            feature = "vulkan-canvas"
        ))]
        live_queries: active.as_ref().and(probe.clone()),
        entry,
        hint_delays,
        #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
        witness,
        dev,
        canvas_exit: Some(exit.clone()),
        follow_canvas_scale: matches!(scale, BackingScale::Window),
        #[cfg(feature = "drawing-activities")]
        commands,
        #[cfg(feature = "activity-queries")]
        activities,
        ..Default::default()
    };
    #[cfg(feature = "app-code")]
    let (queries, supervisor) = if let Some((lib_path, digest, http, identity)) = app_code {
        let code =
            crate::app_code::AppCode::open_file(&lib_path, Some(digest), &plan, http, identity)?;
        (DrawingCalls::AppCode(code), None)
    } else {
        #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
        let observed = probe
            .clone()
            .map(|p| crate::live::Queries::observed(file.clone(), p));
        #[cfg(not(all(feature = "signed-network", feature = "vulkan-canvas")))]
        let observed = None;
        let (q, sup) = observed.unwrap_or_else(|| {
            crate::live::Queries::start(file, Box::new(exact_engine_carrier::Nothing))
        })?;
        (DrawingCalls::Queries(q), Some(sup))
    };
    #[cfg(not(feature = "app-code"))]
    let (queries, supervisor) = {
        #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
        let observed = probe
            .clone()
            .map(|p| crate::live::Queries::observed(file.clone(), p));
        #[cfg(not(all(feature = "signed-network", feature = "vulkan-canvas")))]
        let observed = None;
        let (q, sup) = observed.unwrap_or_else(|| {
            crate::live::Queries::start(file, Box::new(exact_engine_carrier::Nothing))
        })?;
        (q, Some(sup))
    };
    let result = window(name, options, move |font, channels| {
        let (size, scale) = match (scale, channels.events.recv()) {
            (BackingScale::Fixed(s), Ok(Action::Size(w, h))) => (worker::dimensions(w, h)?, s),
            (BackingScale::Window, Ok(Action::CanvasSize(sample))) => {
                (worker::dimensions(sample.w, sample.h)?, sample.scale)
            }
            _ => return Ok(()),
        };
        let clock = wall::Clock::new(&plan)?;
        let origin = clock.as_ref().map_or_else(Instant::now, |c| c.poll.origin);
        let inputs = HostInputs {
            viewport: viewport(size),
            platform: Box::new(font.measurer()),
            column: exact_core_plan::StyleColumn::Neutral,
        };
        let media = crate::host::media_for(&plan);
        let routed = plan.router.is_some();
        let links = api::desktop_links();
        #[cfg(all(
            feature = "signed-live",
            feature = "signed-network",
            feature = "vulkan-canvas"
        ))]
        let links = if active.is_some() {
            api::delivery::live_links(cfg!(feature = "uniform"))
        } else {
            links
        };
        let mut core: CoreEngine = CoreEngine::product(plan, 1, inputs, links)?;
        #[cfg(feature = "drawing-activities")]
        if let Some(identity) = installed {
            core.set_delivery(identity);
        }
        if let Some(c) = clock.as_ref() {
            c.boot(&mut core);
        }
        #[cfg(feature = "activity-queries")]
        let activities = if let Some(make) = service {
            let mut service = make();
            service.origin = origin;
            #[cfg(all(feature = "drawing-activities", feature = "signed-network"))]
            service.subscribe(channels.input.clone());
            if core.set_activities(true, None) != Verdict::Accepted {
                return Err("cannot link the activity display".into());
            }
            Some(service)
        } else {
            None
        };
        let drawers = drawers.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>();
        let mut engine = CoreDrawing::new(core, DrawSession::new(1).advance(), &drawers, scale)?;
        engine
            .open(channels.entry.url())
            .map_err(|e| format!("{e:?}"))?;
        if engine.live_clock(Box::new(move || origin.elapsed().as_secs_f64() * 1000.))
            != Verdict::Accepted
        {
            return Err("cannot install the canvas clock".into());
        }
        let wake = || {
            let input = channels.input.clone();
            move || {
                let _ = input.send(Action::Wake);
            }
        };
        let mail = Arc::new(Mailbox::default());
        mail.wake_with(Box::new(wake()));
        let (done, results) = mpsc::channel();
        let notify = wake();
        let worker = DrawCarrier::start_checked(
            move || data,
            |_| Ok(()),
            move |cap, reply| {
                if done.send((cap, reply)).is_ok() {
                    notify();
                }
            },
            wake(),
        )?;
        let mut session = Session {
            #[cfg(all(
                feature = "signed-live",
                feature = "signed-network",
                feature = "vulkan-canvas"
            ))]
            attempt: active.as_ref().map(|_| activation::Attempt::default()),
            pages,
            #[cfg(feature = "activity-queries")]
            activities,
            engine,
            hosts,
            providers,
            bindings: Vec::new(),
            #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
            probe,
            queries,
            clock,
            size,
            mail,
            worker,
            results,
            painter: painter()?,
            pending: HashMap::new(),
            retire: VecDeque::new(),
            backings: HashMap::new(),
            scene: Default::default(),
            display: Default::default(),
            media,
            nav: Default::default(),
            menus: Default::default(),
            asked: None,
            fields: FieldEvents::default(),
            typed: HashMap::new(),
            scroll: HashMap::new(),
            pictures: HashMap::new(),
            ack: None,
            shown: None,
            dirty: false,
        };
        session.settle()?;
        #[cfg(all(
            feature = "signed-live",
            feature = "signed-network",
            feature = "vulkan-canvas"
        ))]
        if let (Some(active), Some(cancelled)) = (active, live) {
            return active.control(channels.input.clone(), cancelled, |control| {
                worker::drive::<false, _>(
                    session,
                    worker::Interactions {
                        routed,
                        ..Default::default()
                    },
                    Default::default(),
                    images,
                    font.row,
                    origin,
                    channels,
                    Some(control),
                )
            });
        }
        worker::drive::<false, _>(
            session,
            worker::Interactions {
                routed,
                ..Default::default()
            },
            Default::default(),
            images,
            font.row,
            origin,
            channels,
            #[cfg(feature = "signed-live")]
            None,
        )
    });
    #[cfg(all(feature = "signed-network", feature = "vulkan-canvas"))]
    if let Some(stop) = cancel {
        stop();
    }
    if let Some(supervisor) = supervisor {
        supervisor.join().map_err(|_| "query supervisor failed")?;
    }
    result.map(|()| exit.get())
}
