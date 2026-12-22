use super::*;

fn songs(root: &std::path::Path, count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|i| {
            let path = root.join(format!("Part {i}.wav"));
            std::fs::write(&path, [0; 8]).unwrap();
            path
        })
        .collect()
}

#[test]
fn seeded_automation_scroll_expires_queued_and_remounted_track_commands() {
    let root = tempfile::tempdir().unwrap();
    let queue = Playlist::open(&songs(root.path(), 32)).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (800, 600), 120, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let buttons = app.targets().watch_buttons();
    app.dispatch(Input::Expose, show).unwrap();
    let find = |n| {
        buttons
            .current()
            .iter()
            .find(|b| b.name == format!("Play Part {n} · WAV"))
            .map(|b| (b.id, b.bounds))
    };
    assert!(buttons
        .current()
        .iter()
        .any(|b| b.name == "Play" && b.shortcuts == "Space MediaPlayPause"));
    let (first, rect) = find(0).unwrap();
    assert!(find(31).is_none());
    let wheel = |app: &mut Display<Playlist>, delta| {
        app.dispatch(Input::Wheel(rect.x + 4, rect.y + 4, delta), show)
            .unwrap();
    };
    wheel(&mut app, 12.);
    let (current, clipped) = find(0).unwrap();
    assert_eq!(first, current);
    assert!(clipped.h < rect.h && clipped.h > 0);
    assert_eq!(clipped.y, rect.y);
    let second = find(1).unwrap().0;
    let stale = buttons.invoke(second).unwrap();
    let focus = buttons.focus(second).unwrap();
    wheel(&mut app, 8000.);
    assert!(buttons.invoke(first).is_none());
    assert!(find(31).is_some());
    wheel(&mut app, -8000.);
    assert_ne!(find(1).unwrap().0, second);
    assert!(buttons.focus(second).is_none());
    app.deliver(focus, show).unwrap();
    app.deliver(stale, show).unwrap();
    assert_eq!(app.host.text("title").as_deref(), Some("Part 0"));
    assert_ne!(app.host.focus(), app.host.find("play-1"));
    let fresh = find(1).unwrap().0;
    app.deliver(buttons.focus(fresh).unwrap(), show).unwrap();
    assert_eq!(app.host.focus(), app.host.find("play-1"));
    app.deliver(buttons.invoke(fresh).unwrap(), show).unwrap();
    assert_eq!(app.host.text("title").as_deref(), Some("Part 1"));
}

#[test]
fn seeded_automation_duplicate_titles_follow_their_track_when_queued_next() {
    let root = tempfile::tempdir().unwrap();
    let mut files = songs(root.path(), 3);
    files.push(files[1].clone());
    let queue = Playlist::open(&files).unwrap();
    let last = queue.rows[3].0.clone();
    let mut app = Display::with_calls(plan().unwrap(), queue, (800, 720), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let buttons = app.targets().watch_buttons();
    app.dispatch(Input::Expose, show).unwrap();
    let names = || {
        buttons
            .current()
            .iter()
            .filter(|b| b.name == "Play Part 1 · WAV")
            .map(|b| b.id)
            .collect::<Vec<_>>()
    };
    let old = names();
    assert_eq!(old.len(), 2);
    assert_ne!(old[0], old[1]);
    let next = buttons
        .current()
        .iter()
        .find(|b| b.name == "Play Part 1 · WAV next")
        .unwrap()
        .id;
    let stale = buttons.invoke(old[0]).unwrap();
    app.deliver(buttons.invoke(next).unwrap(), show).unwrap();
    assert_eq!(names(), [old[1], old[0]]);
    assert!(buttons.invoke(next).is_none());
    app.deliver(stale, show).unwrap();
    assert_eq!(app.host.text("title").as_deref(), Some("Part 0"));
    app.deliver(buttons.invoke(old[1]).unwrap(), show).unwrap();
    let playing = app.host.companion().audio.values().next().unwrap();
    assert_eq!(playing.source, last);
    click(&mut app, "shuffle");
    click(&mut app, "undo-order");
    assert_eq!(names(), [old[1], old[0]]);
}

#[test]
fn seeded_number_keys_jump_in_tenths_without_starting_playback() {
    let root = tempfile::tempdir().unwrap();
    let queue = Playlist::open(&songs(root.path(), 1)).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let track = app.host.companion().audio.values().next().unwrap().clone();
    let send = |app: &mut Display<Playlist>, event| {
        app.host.audio_event(&track, event).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    };
    let (tx, rx) = std::sync::mpsc::channel();
    app.host.on_media_seek(move |_, s| tx.send(s).unwrap());
    let plain = Held::default();
    let half = Input::Stroke("5", plain, false);
    app.dispatch(half, show).unwrap();
    send(&mut app, AudioEvent::DurationChange(125.));
    for input in [
        Input::Stroke("5", plain, true),
        Input::Stroke(
            "5",
            Held {
                control: true,
                ..plain
            },
            false,
        ),
        Input::Stroke(
            "5",
            Held {
                shift: true,
                ..plain
            },
            false,
        ),
        Input::Stroke(
            "5",
            Held {
                meta: true,
                ..plain
            },
            false,
        ),
        Input::Stroke("5", Held { alt: true, ..plain }, false),
        Input::Stroke("12", plain, false),
    ] {
        app.dispatch(input, show).unwrap();
    }
    assert!(rx.try_recv().is_err());
    app.dispatch(half, show).unwrap();
    assert_eq!(rx.try_recv().unwrap(), 62.);
    app.dispatch(Input::Stroke("2", plain, false), show)
        .unwrap();
    app.dispatch(Input::Stroke("9", plain, false), show)
        .unwrap();
    assert_eq!(app.host.text("time").as_deref(), Some("1:52 / 2:05"));
    assert!(rx.try_recv().is_err());
    send(&mut app, AudioEvent::TimeUpdate(62.));
    assert_eq!(rx.try_recv().unwrap(), 112.);
    send(&mut app, AudioEvent::TimeUpdate(112.));
    app.dispatch(Input::Stroke("0", plain, false), show)
        .unwrap();
    assert_eq!(rx.try_recv().unwrap(), 0.);
    assert!(app.host.companion().audio[&track.node].paused);
}

#[test]
fn seeded_move_buttons_keep_the_song_and_undo_each_change_of_position() {
    let root = tempfile::tempdir().unwrap();
    let queue = Playlist::open(&songs(root.path(), 32)).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |f, _| Ok(f);
    let (tx, rx) = std::sync::mpsc::channel();
    app.host
        .on_text_export(move |_, text| tx.send(text.to_owned()).unwrap());
    app.dispatch(Input::Expose, show).unwrap();
    click(&mut app, "toggle");
    let playing = app.host.companion().audio.values().next().unwrap().clone();
    app.host
        .audio_event(&playing, AudioEvent::TimeUpdate(23.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    click(&mut app, "move-0");
    click(&mut app, "last-0");
    assert!(app.host.find("play-0").is_none());
    click(&mut app, "up-31");
    click(&mut app, "save-playlist");
    assert!(rx
        .try_recv()
        .unwrap()
        .ends_with("Part 30.wav\nPart 0.wav\nPart 31.wav\n"));
    click(&mut app, "down-30");
    click(&mut app, "first-31");
    assert_eq!(app.host.text("time").as_deref(), Some("0:23 / –:––"));
    assert_eq!(app.host.text("status").as_deref(), Some("Now playing"));
    app.dispatch(Input::Stroke("Escape", Held::default(), false), show)
        .unwrap();
    assert!(app.host.find("last-0").is_none());
    assert_eq!(app.host.focus(), Some(app.host.find("move-0").unwrap()));
    click(&mut app, "undo-order");
    click(&mut app, "save-playlist");
    assert!(rx
        .try_recv()
        .unwrap()
        .ends_with("Part 31.wav\nPart 0.wav\n"));
    click(&mut app, "redo-order");
    app.host.audio_event(&playing, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(app.host.title(), Some("Part 1 — Player"));
}

#[test]
fn seeded_automation_volume_shares_keyboard_steps_without_invoking_a_button() {
    let root = tempfile::tempdir().unwrap();
    let queue = Playlist::open(&songs(root.path(), 2)).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (800, 600), 120, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let watch = app.targets().watch_buttons();
    assert!(watch.sliders().is_empty());
    app.dispatch(Input::Expose, show).unwrap();
    let volume = || {
        watch
            .sliders()
            .into_iter()
            .find(|s| s.name == "Volume percent")
            .unwrap()
    };
    let item = volume();
    let id = item.id;
    assert!(!item.bounds.is_empty() && item.enabled);
    assert_eq!(
        (item.range.min, item.range.max, item.range.value),
        (0., 100., 100.)
    );
    assert_eq!(
        (item.range.small_change, item.range.large_change),
        (1., 10.)
    );
    assert!(!watch.current().iter().any(|b| b.id == id));
    assert!(watch.invoke(id).is_none());
    let play = watch
        .current()
        .iter()
        .find(|b| b.name == "Play")
        .unwrap()
        .id;
    assert!(watch.set_value(play, 10.).is_none());
    for value in [f64::NAN, -0.1, 100.1, f64::INFINITY] {
        assert!(watch.set_value(id, value).is_none());
    }
    let first = watch.set_value(id, 25.).unwrap();
    assert!(!first.picker_acceptance()("selected"));
    assert!(watch.set_value(id, 50.).is_none());
    drop(first);
    let focus = app.host.focus();
    app.deliver(watch.set_value(id, 62.8).unwrap(), show)
        .unwrap();
    assert_eq!(app.host.focus(), focus);
    assert_eq!(volume().range.value, 63.);
    assert_eq!(app.host.text("percent").as_deref(), Some("63%"));
    app.deliver(watch.focus(id).unwrap(), show).unwrap();
    assert!(volume().focused);
    app.dispatch(Input::Stroke("PageDown", Held::default(), false), show)
        .unwrap();
    assert_eq!(volume().range.value, 53.);
    let r = volume().bounds;
    let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
    app.dispatch(Input::Down(x, y), show).unwrap();
    assert!(app.host.pointer_pressed());
    app.dispatch(Input::Drag(x - 20), show).unwrap();
    assert_eq!(volume().range.value, 53.);
    assert!(watch.set_value(id, 20.).is_none());
    app.dispatch(Input::Cancel, show).unwrap();
    assert_eq!(volume().range.value, 53.);
    let stale = watch.set_value(id, 1.).unwrap();
    let next = watch
        .current()
        .iter()
        .find(|b| b.name == "Next")
        .unwrap()
        .id;
    app.deliver(watch.invoke(next).unwrap(), show).unwrap();
    assert_eq!(app.host.text("title").as_deref(), Some("Part 1"));
    app.deliver(stale, show).unwrap();
    assert_eq!(volume().id, id);
    assert_eq!(volume().range.value, 53.);
    let update = watch.set_value(id, 72.).unwrap();
    assert!(app.deliver(update, |_, _| Err("refused".into())).is_err());
    assert_eq!(volume().range.value, 53.);
    app.dispatch(Input::Expose, show).unwrap();
    assert_eq!(volume().range.value, 72.);
}

#[test]
fn seeded_automation_seek_expires_across_equal_duration_tracks_and_return() {
    let root = tempfile::tempdir().unwrap();
    let queue = Playlist::open(&songs(root.path(), 2)).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (800, 600), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let watch = app.targets().watch_buttons();
    app.dispatch(Input::Expose, show).unwrap();
    let timeline = || {
        watch
            .sliders()
            .into_iter()
            .find(|s| s.name == "Playback position in seconds")
            .unwrap()
    };
    let first = timeline();
    assert!(!first.enabled);
    assert!(watch.focus(first.id).is_none());
    assert!(watch.set_value(first.id, 1.).is_none());
    let duration = |app: &mut Display<Playlist>| {
        let song = app.host.companion().audio.values().next().unwrap().clone();
        app.host
            .audio_event(&song, AudioEvent::DurationChange(120.))
            .unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    };
    duration(&mut app);
    assert_eq!(first.id, timeline().id);
    assert_eq!(timeline().range.max, 120.);
    let (tx, rx) = std::sync::mpsc::channel();
    app.host.on_media_seek(move |_, s| tx.send(s).unwrap());
    let old = watch.set_value(first.id, 35.).unwrap();
    click(&mut app, "play-1");
    duration(&mut app);
    app.deliver(old, show).unwrap();
    assert!(rx.try_recv().is_err());
    assert!(watch.set_value(first.id, 30.).is_none());
    let second = timeline();
    assert_ne!(first.id, second.id);
    click(&mut app, "play-0");
    duration(&mut app);
    assert_ne!(first.id, timeline().id);
    assert!(watch.focus(second.id).is_none());
    app.deliver(watch.set_value(timeline().id, 120.).unwrap(), show)
        .unwrap();
    assert_eq!(rx.try_recv().unwrap(), 119.);
    assert_eq!(timeline().range.value, 119.);
    assert!(rx.try_recv().is_err());

    let playing = app.host.companion().audio.values().next().unwrap().clone();
    let before = timeline().id;
    click(&mut app, "repeat");
    click(&mut app, "repeat");
    app.host.audio_event(&playing, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    duration(&mut app);
    assert_ne!(timeline().id, before);
    assert!(watch.set_value(before, 2.).is_none());
    assert_eq!(timeline().range.value, 0.);
}
