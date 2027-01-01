//! The engine thread of one window: it takes the messages, wakes for timers and shows each frame.
use super::*;

pub(super) fn tick(window: &Targets, sender: &Option<std::sync::Weak<Sender<Message>>>) {
    if let Some(tx) = sender.as_ref().and_then(std::sync::Weak::upgrade) {
        let turn = window.capture(Input::Tick);
        #[cfg(feature = "fields")]
        tx.wake(turn);
        // A full channel already has a turn waiting to drain the mailbox.
        #[cfg(not(feature = "fields"))]
        let _ = tx.try_send(turn);
    }
}

pub(super) fn engine<C: crate::Sources>(
    handle: usize,
    mut app: App<C>,
    size: (u32, u32),
    dpi: u32,
    targets: Targets,
    rx: Receiver<Message>,
    sender: Option<std::sync::Weak<Sender<Message>>>,
    #[cfg(feature = "before-unload")] decisions: Option<closing::Decisions>,
    #[cfg(all(feature = "titlebar", not(feature = "warp")))] cutout: Option<
        crate::titlebar::Cutout,
    >,
) -> Result<(), String> {
    #[cfg(feature = "player")]
    let audio = app.calls.media();
    #[cfg(feature = "outside")]
    let preview = exact_core_plan::show_file_required(app.program.app.plan())
        .then(|| app.calls.preview_files())
        .flatten();
    #[cfg(feature = "share")]
    let shared = app.calls.preview_files();
    #[cfg(feature = "sounds")]
    let sounds = app.calls.sounds().cloned();
    #[cfg(feature = "drops")]
    let mut dropped = targets
        .tree
        .drops
        .is_some()
        .then(Box::<crate::drops::Drops>::default);
    #[cfg(feature = "controls")]
    let files = exact_core_plan::needs_file_picker(app.program.app.plan());
    #[cfg(feature = "drops")]
    let files = files || dropped.is_some();
    #[cfg(feature = "controls")]
    let mut files = files.then(Box::<crate::files::Files>::default);
    let window = targets.clone();
    let wake = {
        let sender = sender.clone();
        move || tick(&window, &sender)
    };
    #[cfg(feature = "drops")]
    let ended = wake.clone();
    #[cfg(all(feature = "authored-tests", feature = "shell"))]
    let framed = app.framed();
    #[cfg(all(feature = "authored-tests", not(feature = "shell")))]
    let framed = true;
    let mut display = Display::start(
        &app.program,
        app.calls,
        size,
        dpi,
        targets.clone(),
        wake.clone(),
    )?;
    #[cfg(feature = "custom-sidebar")]
    let mut sidebar_shown = None;
    #[cfg(feature = "custom-sidebar")]
    {
        display
            .host
            .set_custom_sidebar(Some(display::paint::SidebarHost {
                width: sidebar::DEFAULT_WIDTH as u32,
                height: 0,
                separated: false,
            }))?;
    }
    #[cfg(all(windows, feature = "uniform"))]
    let elsewhere = display.present_uniform(handle, wake.clone())?;
    #[cfg(not(all(windows, feature = "uniform")))]
    let elsewhere = false;
    #[cfg(feature = "picker-result")]
    if let Some((slot, _)) = &app.choice {
        if display.host.root_string(slot) != Some("") {
            return Err(format!("Start the picker with an empty string in {slot}."));
        }
    }
    #[cfg(feature = "quads")]
    if app.animation.is_none() {
        app.animation = Animation::from_contract(&mut display.host);
    }
    #[cfg(feature = "copy-text")]
    let press = {
        let current = std::rc::Rc::new(std::cell::Cell::new(None));
        // A report of an `iframe` brings the press of its link, which the message does not have.
        let press = {
            let message = current.clone();
            #[cfg(feature = "web")]
            let targets = targets.clone();
            move || {
                let press = message.get();
                #[cfg(feature = "web")]
                let press = targets.told_press().or(press);
                press
            }
        };
        #[cfg(feature = "text-export")]
        if C::TEXT_EXPORT {
            let press = press.clone();
            let copies = targets.copies.clone();
            display.host.on_text_export(move |name, text| {
                copies
                    .lock()
                    .unwrap()
                    .offer(press(), name, text, || unsafe {
                        PostMessageW(handle as HWND, save::PICK, 0, 0) != 0
                    });
            });
        }
        #[cfg(feature = "outside")]
        let file_press = press.clone();
        let copies = targets.copies.clone();
        let queue = move |output| {
            let queued = copies.lock().unwrap().queue(press(), output, || unsafe {
                PostMessageW(handle as HWND, WRITE, 0, 0) != 0
            });
            if !queued {
                eprintln!("Windows declined a stale, invalid or excess clipboard write or link");
            }
        };
        #[cfg(feature = "outside")]
        if C::OUTSIDE {
            let queue = queue.clone();
            let show = preview.map(|files| {
                let copies = targets.copies.clone();
                preview::worker(files, move |press, file| {
                    if let Err(reason) = copies::preview(
                        &copies,
                        press,
                        move || file.launch(),
                        || unsafe { PostMessageW(handle as HWND, WRITE, 0, 0) != 0 },
                    ) {
                        eprintln!("showFile: {reason}");
                    }
                })
            });
            use display::host::Launch;
            #[cfg(feature = "share")]
            let panel = targets.share.clone();
            display.host.on_launch(move |request| match request {
                Launch::Web(address) => queue(copies::Output::Open(address.into())),
                Launch::File { path, title } => {
                    let (Some(worker), Some(token)) = (&show, file_press()) else {
                        return eprintln!("showFile: no current press or file viewer");
                    };
                    if !worker.offer((token, path.to_owned(), title.to_owned())) {
                        eprintln!("showFile: viewer queue unavailable");
                    }
                }
                #[cfg(feature = "share")]
                Launch::Share(request) => share::offer(handle, &panel, *request, shared.clone()),
            });
        }
        display
            .host
            .on_copy(move |text| queue(copies::Output::Copy(text.into())));
        current
    };
    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
    let cutout = cutout.as_ref();
    #[cfg(feature = "system-theme")]
    let mut shade = None;
    #[cfg(feature = "system-theme")]
    let title_bar = |dark| unsafe {
        #[cfg(all(feature = "titlebar", not(feature = "warp")))]
        if let Some(cutout) = cutout {
            return cutout.set_dark(handle as _, dark);
        }
        theme::title_bar(handle as _, dark);
    };
    let start = Instant::now();
    #[cfg(feature = "place")]
    let start = display.host.origin().unwrap_or(start);
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    display.host.lend_clock(Box::new(now))?;
    #[cfg(feature = "sounds")]
    if let Some(files) = sounds {
        let open = Box::new(move || speaker::open(start));
        crate::sound::connect(&mut display, files, open);
    }
    #[cfg(feature = "motion")]
    display.motion_clock(now);

    #[cfg(feature = "warp")]
    let premultiplied = cfg!(feature = "quads")
        && retained::input_driven(&mut display.host, app.animation.as_ref());

    // One frame in flight. Only the engine thread waits for the result.
    let (frames, incoming) = mpsc::sync_channel::<(Frame, Vec<Quad>, (u32, u32), TextLayer)>(0);
    let (results, done) = mpsc::sync_channel(0);
    thread::scope(|scope| {
        #[cfg(feature = "player")]
        let playback = audio.map(|files| {
            let players = playback::Players::connect(&mut display, &files);
            let slot = targets.playback.clone();
            #[cfg(feature = "video-feed")]
            let rates = playback::Rates::default();
            let start_player = move || {
                let slot = slot.clone();
                let publish = move |paused| transport::publish(handle, slot.as_deref(), paused);
                playback::Playback::start(
                    scope,
                    handle,
                    files.clone(),
                    C::MEDIA_TIME,
                    C::MEDIA_SEEK,
                    #[cfg(feature = "video-feed")]
                    rates.clone(),
                    wake.clone(),
                    publish,
                )
            };
            (players, start_player)
        });
        scope.spawn(move || {
            let aware =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if aware.is_null() {
                let failure = error("SetThreadDpiAwarenessContext");
                if incoming.recv().is_ok() {
                    let _ = results.send(Err(failure));
                }
                return;
            }
            #[cfg(feature = "warp")]
            let mut present = composition::presenter(handle, premultiplied);
            #[cfg(not(feature = "warp"))]
            let present = |frame: &Frame, _: &[Quad], pixels, _: &TextLayer| {
                blit(
                    handle as HWND,
                    frame,
                    pixels,
                    #[cfg(feature = "titlebar")]
                    cutout,
                )
            };
            for (frame, batch, pixels, text) in incoming {
                if results
                    .send(present(&frame, &batch, pixels, &text).map(|_| (frame, batch)))
                    .is_err()
                {
                    break;
                }
            }
        });
        let show = move |frame: Frame, batch: Vec<Quad>, pixels, text| {
            if elsewhere {
                return Ok((frame, batch));
            }
            frames
                .send((frame, batch, pixels, text))
                .map_err(|_| "presenter stopped")?;
            done.recv().map_err(|_| "presenter stopped")?
        };
        #[cfg(feature = "authored-tests")]
        let (mut delivered, mut hold, mut dragging) = (Ok(0), None, false);
        #[cfg(feature = "authored-tests")]
        let (mut client, mut changes) = ([size.0, size.1, dpi], Vec::new());
        let mut input = targets.capture(Input::Tick);
        let mut pending = None;
        #[cfg(feature = "app-code")]
        let mut last_stream_frame: Option<Duration> = None;
        let mut minimized = false;
        // The window was asked to come back and has not yet.
        #[cfg(feature = "controls")]
        let mut returns = false;
        #[cfg(feature = "resident")]
        let mut page = size;
        #[cfg(feature = "post-attention")]
        let mut minimized_at = 0;
        #[cfg(feature = "tray")]
        let (mut icons, mut commands) = (tray::Painter::default(), None);
        #[cfg(feature = "tray")]
        let mut needs_icon =
            targets.look.kept.now().0 && !app.shell.as_ref().is_some_and(|s| s.keep);
        let mut caption = String::new();
        #[cfg(not(feature = "shell"))]
        let untitled = "Exact".to_owned();
        #[cfg(feature = "shell")]
        let (untitled, mut opened) = match app.shell.take() {
            Some(shell) => shell.start(&mut display),
            None => ("Exact".to_owned(), None),
        };
        loop {
            #[cfg(feature = "app-windows")]
            if let Some(seat) = &app.seat {
                seat.follow(&mut display.host);
            }
            #[cfg(feature = "authored-tests")]
            if let Some(request) = input.request.take() {
                match request {
                    observations::Request::Hold(n) => hold = Some(n),
                    request => {
                        delivered = delivered.and_then(|n| request.deliver(&display, n));
                    }
                }
            }
            #[cfg(feature = "slider")]
            if let Some(drag) = input.drag.take() {
                if let Some(x) = drag.lock().unwrap().take() {
                    input.input = Input::Drag(x);
                }
            }
            #[cfg(feature = "shell")]
            shell::latest(&mut input);
            #[cfg(feature = "text-export")]
            if let Some(job) = input.save.take() {
                job.write(handle, &targets)?;
            }
            #[cfg(feature = "controls")]
            if let Some(files) = &mut files {
                #[cfg(feature = "copy-text")]
                let refused = files.finish_with_press(&mut display.host, |interval| {
                    let active = interval == targets.copies.lock().unwrap().interval();
                    press.set(active.then_some(interval));
                    active
                })?;
                #[cfg(feature = "copy-text")]
                press.set(None);
                #[cfg(not(feature = "copy-text"))]
                let refused = files.finish(&mut display.host)?;
                if let Some(why) = refused {
                    let why = options::failure(why);
                    if unsafe { PostMessageW(handle as HWND, options::FAILED, why, 0) } == 0 {
                        return Err(error("posting a file import error"));
                    }
                }
            }
            #[cfg(feature = "system-theme")]
            display.host.set_dark(targets.dark.get());
            #[cfg(feature = "post-attention")]
            if matches!(input.input, Input::Size(..) | Input::Resize(..)) {
                minimized_at = input.minimized_at;
            }
            #[cfg(feature = "authored-tests")]
            crate::authored::resize(&mut client, &mut changes, &input.input);
            match input.input {
                Input::Size(w, h) | Input::Resize((w, h), _) => minimized = w == 0 || h == 0,
                _ => (),
            }
            // A hidden window draws nothing, as a minimized one.
            #[cfg(feature = "resident")]
            let minimized = minimized || targets.look.kept.now().0;
            #[cfg(feature = "appearance")]
            targets.look.apply(&mut display, minimized)?;
            if app.animation.is_none() {
                input = display.sample(input, &mut pending, || rx.try_recv().ok())?;
            }
            // `sample` can have taken a later size.
            #[cfg(feature = "resident")]
            {
                match input.input {
                    Input::Resize((w, h), _) if w != 0 && h != 0 => page = (w, h),
                    _ => (),
                }
                display.host.follow_screen(targets.look.fills(page))?;
            }
            #[cfg(feature = "text-drag")]
            let down = outgoing::receive(handle, &mut display, &mut input);
            #[cfg(feature = "copy-text")]
            press.set(input.press);
            #[cfg(feature = "tray")]
            if let Some((node, generation)) = input.status.take() {
                display.host.press_placed(node, generation)?;
            }
            #[cfg(feature = "tray")]
            if let Some(event) = input.popover.take() {
                match event {
                    popover::Event::Show { serial, button } => {
                        display.host.press_menu_show(serial, button)?;
                    }
                    popover::Event::Close(closed) => {
                        if let Some(button) = closed.button {
                            display.host.focus_by_press(button);
                        }
                        display.host.close_menu(closed.serial, closed.picked)?;
                    }
                }
            }
            #[cfg(feature = "shortcut-menu")]
            let request = shortcut::receive(&mut display, &mut input)?;
            #[cfg(feature = "before-unload")]
            let requested = matches!(input.input, Input::Close);
            #[cfg(feature = "picker-result")]
            let accepts = input.picker_acceptance();
            #[cfg(feature = "player")]
            if let (Input::Expose, Some((players, _))) = (&input.input, &playback) {
                players.expose();
            }
            #[cfg(feature = "authored-tests")]
            {
                delivered = delivered.and_then(|n| {
                    crate::authored::observe(&display, &input, n, &mut dragging).map_err(|why| {
                        crate::authored::refusal(&display, None, observations::native(handle), why)
                    })
                });
            }
            #[cfg(feature = "surfaces")]
            if let Some(event) = input.composition.take() {
                display.view.surfaces.edit(&event.0, event.1);
            }
            let running = if cfg!(feature = "quads") {
                let animation = app.animation.as_mut().map(|a| (a, start.elapsed()));
                display.composed_text(input, animation, &show)?
            } else {
                display.deliver(input, |frame, pixels| {
                    show(frame, Vec::new(), pixels, TextLayer::default()).map(|(f, _)| f)
                })?
            };
            #[cfg(feature = "app-windows")]
            match &app.seat {
                Some(seat) if !seat.report(&mut display.host) => break,
                None if display.host.opens_window() => {
                    return Err("The page opened another window, and a test drives one.".into());
                }
                _ => {}
            }
            #[cfg(feature = "shell")]
            {
                shell::point(handle, &targets, display.host.cursor());
                #[cfg(feature = "custom-sidebar")]
                {
                    let active = display.host.has_custom_sidebar();
                    if sidebar_shown.replace(active) != Some(active) {
                        let _ = unsafe {
                            PostMessageW(handle as HWND, sidebar::ACTIVE, usize::from(active), 0)
                        };
                    }
                }
                if let Some(opened) = opened.take() {
                    let window = shell::Window::new(handle);
                    #[cfg(feature = "app-windows")]
                    let window = window.among(app.seat.as_ref().map(|s| s.windows().clone()));
                    opened(window);
                }
            }
            #[cfg(feature = "text-drag")]
            if let Some(ticket) = down {
                ticket.arm(targets.version.load(std::sync::atomic::Ordering::Acquire));
            }
            #[cfg(feature = "copy-text")]
            press.set(None);
            #[cfg(feature = "system-theme")]
            if shade.replace(display.host.dark()) != Some(display.host.dark()) {
                title_bar(display.host.dark());
            }
            if !running {
                #[cfg(feature = "before-unload")]
                if let Some(decisions) = &decisions {
                    if !closing::commit(handle, decisions, &display)? {
                        display.host.take_close();
                        input = targets.capture(Input::Tick);
                        continue;
                    }
                }
                #[cfg(feature = "picker-result")]
                if let Some((slot, tx)) = app.choice {
                    if let Some(key) = display.host.root_string(slot).filter(|key| accepts(key)) {
                        let _ = tx.send(key.to_owned());
                    }
                }
                break;
            }
            #[cfg(feature = "drops")]
            if let Some((dropped, files)) = dropped.as_mut().zip(files.as_mut()) {
                if let Some(why) = display.follow_drag(dropped, files, &ended)? {
                    targets.drop_failed(why);
                    if unsafe { PostMessageW(handle as HWND, drops::FAILED, 0, 0) } == 0 {
                        return Err(error("posting a failed drop"));
                    }
                }
                if display.host.stale() {
                    pending.get_or_insert_with(|| targets.capture(Input::Tick));
                }
            }
            // The window hides only once an icon can bring it back.
            #[cfg(feature = "tray")]
            {
                // Only the first frame can tell whether a conditional status item is present.
                if std::mem::take(&mut needs_icon) && display.host.statuses().is_empty() {
                    resident::ask(handle, true);
                }
                if app.program.tray.is_some() {
                    icons.publish(&display.host, &targets.tray);
                }
                bar::publish(&display.host, &targets.bar, &mut commands, handle);
            }
            #[cfg(feature = "resident")]
            if let Some(show) = display.host.take_window() {
                resident::ask(handle, show);
                #[cfg(feature = "controls")]
                {
                    returns = show;
                }
            }
            #[cfg(feature = "resident")]
            if let Some(full) = display.host.take_screen() {
                resident::fill(handle, full);
            }
            #[cfg(feature = "post-attention")]
            if let Some(slot) = &targets.attention {
                if display.host.take_post_attention()
                    && minimized
                    && slot.lock().unwrap().request(minimized_at)
                {
                    if unsafe { PostMessageW(handle as HWND, ATTENTION, 0, 0) } == 0 {
                        slot.lock().unwrap().take(true);
                    }
                }
            }
            if let Some(slot) = &targets.caption {
                let title = display
                    .host
                    .title()
                    .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
                    .unwrap_or(&untitled);
                if title != caption {
                    title.clone_into(&mut caption);
                    let wide = title.encode_utf16().chain([0]).collect();
                    let notify = slot.lock().unwrap().replace(wide).is_none();
                    if notify && unsafe { PostMessageW(handle as HWND, CAPTION, 0, 0) } == 0 {
                        return Err(error("posting the window title"));
                    }
                }
            }
            #[cfg(feature = "fields")]
            if !minimized {
                entry::publish(handle, &mut display)?;
            }
            #[cfg(feature = "forms")]
            display.answer_key();
            #[cfg(feature = "surfaces")]
            ime::publish(handle, &targets, display.view.surfaces.target())?;
            // A document goes on behind a minimized window.
            #[cfg(feature = "web")]
            frames::publish(handle, &mut display)?;
            #[cfg(feature = "controls")]
            {
                let mut pending = targets.options.lock().unwrap();
                let here = pending.follow(&mut display.host, minimized, &mut returns);
                drop(pending);
                if here {
                    options::queue(handle, &mut display, files.as_deref_mut(), &sender);
                }
            }
            #[cfg(feature = "tray")]
            popover::publish(handle, &mut display, minimized)?;
            #[cfg(feature = "hints")]
            let active = !minimized && targets.look.active();
            #[cfg(feature = "hints")]
            hints::publish(handle, &mut display, start.elapsed(), active)?;
            #[cfg(feature = "before-unload")]
            if requested {
                closing::notify(handle)?;
            }
            #[cfg(feature = "shortcut-menu")]
            if let Some(at) = request {
                shortcut::queue(handle, &display, at)?;
            }
            #[cfg(feature = "player")]
            if let Some((players, start)) = &playback {
                let pressed = display.host.pointer_pressed();
                let changed = players.update(
                    &mut display,
                    minimized,
                    targets.buttons.media(),
                    start,
                    || {
                        if pending.is_none() {
                            pending = rx.try_recv().ok();
                        }
                        pending.is_none() && !pressed
                    },
                )?;
                if changed {
                    pending.get_or_insert_with(|| targets.capture(Input::Tick));
                }
            }
            // The window has its messages about fields and documents by now.
            #[cfg(feature = "authored-tests")]
            if observations::publish(
                &display,
                handle,
                &delivered,
                framed && !elsewhere,
                hold,
                &changes,
            )? {
                observations::keep_still(hold.take())?;
            }
            let clock = start.elapsed();
            #[cfg(feature = "app-code")]
            let stream_due = if display.host.has_pending_latest_streams() {
                let period = if minimized {
                    Duration::from_millis(50)
                } else {
                    Duration::from_secs_f64(frame_time() / 1000.0)
                };
                let due = last_stream_frame.map(|last| last + period).unwrap_or(clock);
                if clock >= due {
                    display.host.flush_latest_streams()?;
                    last_stream_frame = Some(clock);
                    if display.host.stale() {
                        pending.get_or_insert_with(|| targets.capture(Input::Tick));
                    }
                    None
                } else {
                    Some(due)
                }
            } else {
                None
            };
            let deadline = display
                .host
                .deadline()
                .map(|at| Duration::from_secs_f64(at / 1000.0));
            let sample = app
                .animation
                .as_ref()
                .filter(|_| !minimized)
                .and_then(Animation::deadline);
            #[cfg(feature = "motion")]
            let motion = display.motion_due(frame_time);
            #[cfg(feature = "motion")]
            let sample = sample.into_iter().chain(motion.map(|wait| clock + wait));
            #[cfg(feature = "hints")]
            let sample = sample.into_iter().chain(display.hint_due());
            #[cfg(feature = "shell")]
            let sample = {
                let rest = display.host.rest_due();
                let wait = rest.map(|at| at.saturating_duration_since(Instant::now()));
                sample.into_iter().chain(wait.map(|wait| clock + wait))
            };
            #[cfg(feature = "app-code")]
            let sample = sample.into_iter().chain(stream_due);
            input = if let Some(event) = pending.take() {
                event
            } else {
                match deadline.into_iter().chain(sample).min() {
                    Some(at) => {
                        let wait = at.saturating_sub(clock);
                        match rx.recv_timeout(wait) {
                            Ok(event) => event,
                            Err(RecvTimeoutError::Timeout) => targets.capture(Input::Tick),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    None => match rx.recv() {
                        Ok(event) => event,
                        Err(_) => break,
                    },
                }
            };
            // Neither a continuous input stream nor a timer faster than
            // the display should starve the other.
            display.host.wake(now())?;
        }
        Ok(())
    })
}

/// How long the display shows one frame, in milliseconds.
#[cfg(any(feature = "motion", feature = "app-code"))]
fn frame_time() -> f64 {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
    let mut timing = DWM_TIMING_INFO {
        cbSize: size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    let read = unsafe { DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut timing) };
    let rate = timing.rateRefresh;
    let frame = 1000. * f64::from(rate.uiDenominator) / f64::from(rate.uiNumerator);
    let sane = read >= 0 && (1. ..=100.).contains(&frame);
    if sane {
        frame
    } else {
        1000. / 60.
    }
}
