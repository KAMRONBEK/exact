//! A real pointer on a gesture and a button, one inside the other, and what a photo reports.
use super::*;
use exact_motion::gesture::GestureCommitKind::{self, PanRelease, TransformRelease};

const SOURCE: &str = r#"component App
  state n = 0
  action act
    n = n + 1
  action pan(vx: number, vy: number)
    n = n + 1
  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number)
    n = n + 1
  view
    column
      button press=act appearance="none" padding=0 width=240 height=60
        column
          column width=240 height=60 gesture="swipe(both, knee=40, commit=110)" swipeleft=act swiperight=act
            text "Swipe"
      button press=act appearance="none" padding=0 width=240 height=60
        column width=240 height=60 gesture="long-press(duration=0.3); pan; sequence(0, 1)" longpress=act panrelease=pan
          text "Hold"
      button press=act appearance="none" padding=0 width=240 height=60
        column width=240 height=60 gesture="photo-transform; tap(taps=2); simultaneous(0, 1)" transformrelease=place dblclick=act
          text "Photo"
      column width=240 height=60 gesture="swipe(both, knee=20%, commit=110)" swipeleft=act swiperight=act
        button "Inside a swipe" press=act appearance="none" width=240 height=60
      column width=240 height=60 gesture="photo-transform; tap(taps=2); simultaneous(0, 1)" transformrelease=place dblclick=act
        button "Inside a photo" press=act appearance="none" width=240 height=60
      column width=240 height=60 gesture="swipe(both, knee=40, commit=110, cancel-press=knee)" swipeleft=act swiperight=act
        button "Until the knee" press=act appearance="none" width=240 height=60
      button press=act appearance="none" padding=0 width=240 height=60
        column width=240 height=60 gesture="swipe(both, knee=40, commit=110, cancel-press=knee)" swipeleft=act swiperight=act
          text "Around"
      column width=240 height=60 gesture="swipe(both, knee=40, commit=110, cancel-press=knee)" swipeleft=act swiperight=act
        button "x" press=act appearance="none" padding=0 margin-left=85 width=30 height=60
      column width=240 height=60 gesture="pan(x, slop=12, cross-slop=30); pan(y, slop=30, cross-slop=12)" panrelease=pan
        text "Two pans"
      column width=240 height=60 gesture="pan(x, slop=12, cross-slop=30, pointers=1..2); pan(y, slop=30, cross-slop=12, pointers=1..2); photo-transform(min-scale=1, max-scale=4); pinch(min-delta=0); simultaneous(0, 2); simultaneous(1, 2); simultaneous(2, 3); exclusive(3, 0); exclusive(3, 1)" panrelease=pan transformrelease=place
        text "Two pans and a photo"
"#;

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_gesture_inside_a_button_takes_its_press() {
    let host: Host =
        Host::boot(contract::compile(SOURCE).unwrap(), "/", (), (), (240, 600)).unwrap();
    let mut frames = replies_with::<true>(host, [Action::End], Options::default());
    let frame = frames.swap_remove(0);
    let mut rests = Vec::new();
    let (tx, rx) = mpsc::channel();
    let fixed = Fixed::new();
    let mut mounted = HashMap::<Target, Native>::new();
    for c in &frame.controls {
        let mut native = Native::bind(
            c,
            tx.clone(),
            Rc::new(Cell::new(0)),
            &Default::default(),
            None,
            #[cfg(feature = "providers")]
            &views::Registry::default(),
        )
        .unwrap();
        if c.meta.has_gesture {
            rests.push(gesture::attach(c, &native.widget, tx.clone(), 0, None).unwrap());
        }
        native.apply(c, 0, &mut Default::default());
        let parent = c.parent.map_or(&fixed, |p| mounted[&p].container());
        parent.put(&native.widget, c.rect.x.into(), c.rect.y.into());
        mounted.insert(c.target, native);
    }
    let title = format!("Gestures-{}", std::process::id());
    let window = Window::builder().title(&title).child(&fixed).build();
    window.set_titlebar(Some(&gtk4::HeaderBar::new()));
    window.present();
    composition::wait_for_editor_frame(&window);
    let bounds = fixed.compute_bounds(&window).unwrap();
    let (dx, dy) = window.surface_transform();
    let origin = (dx as i32 + bounds.x() as i32, dy as i32 + bounds.y() as i32);
    let held = Cell::new(false);
    // Each step moves the pointer from where it went down and then waits.
    let drag_to = |row: i32, steps: &[(i32, i32, &str)]| {
        let mut run = std::process::Command::new("xdotool");
        run.args(["search", "--onlyvisible", "--name", &title]);
        for (i, (x, y, wait)) in steps.iter().enumerate() {
            let x = (origin.0 + 100 + x).to_string();
            let y = (origin.1 + row * 60 + 40 + y).to_string();
            run.args(["mousemove", "--window", "%1", &x, &y]);
            if i == 0 {
                run.args(["mousedown", "1"]);
            }
            run.args(["sleep", wait]);
        }
        let finish = |run: &mut std::process::Command| {
            let mut child = run.spawn().unwrap();
            while child.try_wait().unwrap().is_none() {
                composition::wait_for_editor_frame(&window);
            }
            for _ in 0..5 {
                composition::wait_for_editor_frame(&window);
            }
        };
        let pressed = |n: &Native| n.widget.state_flags().contains(gtk4::StateFlags::ACTIVE);
        finish(&mut run);
        held.set(mounted.values().any(pressed));
        finish(std::process::Command::new("xdotool").args(["mouseup", "1"]));
        assert!(!mounted.values().any(pressed), "row {row} stays pressed");
        rx.try_iter()
            .map(|action| match action {
                Action::Press(_) | Action::Click(..) => "press".into(),
                Action::Gesture(_, _, PanRelease { clause, .. }) => format!("pan {clause}"),
                Action::Gesture(_, _, kind) => {
                    let kind = format!("{kind:?}");
                    kind.split(' ').next().unwrap().to_owned()
                }
                _ => "other".into(),
            })
            .collect::<Vec<_>>()
    };
    let act = |row: i32, steps: &[(i32, &str)]| {
        let steps: Vec<_> = steps.iter().map(|&(x, wait)| (x, 0, wait)).collect();
        drag_to(row, &steps)
    };
    let tap = [(0, "0.05")];
    let drag = [(0, "0.05"), (12, "0.05"), (30, "0.05"), (70, "0.05")];
    let cases: [(i32, &[(i32, &str)], &[&str]); 17] = [
        (0, &tap, &["press"]),
        (0, &drag, &["SwipeRight"]),
        // Short of the knee, the swipe calls no handler.
        (0, &drag[..3], &[]),
        (1, &tap, &["press"]),
        (1, &[(0, "0.6")], &["LongPress"]),
        (2, &tap, &["press"]),
        (2, &drag, &["TransformRelease"]),
        // Each button still answers after a gesture has taken its press.
        (0, &tap, &["press"]),
        (1, &tap, &["press"]),
        (2, &tap, &["press"]),
        (3, &tap, &["press"]),
        // This knee is a fifth of the width, or 48.
        (3, &drag, &["SwipeRight"]),
        (3, &[(0, "0.05"), (12, "0.05"), (55, "0.05")], &[]),
        (4, &tap, &["press"]),
        (4, &drag, &["TransformRelease"]),
        (4, &[(0, "0.05"), (3, "0.05")], &["press"]),
        (
            4,
            &[(0, "0.05"), (6, "0.05"), (0, "0.05")],
            &["TransformRelease"],
        ),
    ];
    for (row, steps, expected) in cases {
        assert_eq!(act(row, steps), expected, "row {row}: {steps:?}");
    }
    // With `cancel-press=knee` the button inside or around the swipe keeps its press, and looks
    // pressed, until the drag first reaches the knee. A drag counts from where it began.
    let (short, back) = ([0, 12, 30], [0, 12, 30, 70, 30]);
    let cases: [(&[i32], bool, &[&str]); 4] = [
        (&short, true, &["press"]),
        (&back, false, &[]),
        (&back[..4], false, &["SwipeRight"]),
        (&short, true, &["press"]),
    ];
    for row in [5, 6] {
        for (xs, looks, expected) in cases {
            let steps: Vec<_> = xs.iter().map(|&x| (x, "0.05")).collect();
            assert_eq!(act(row, &steps), expected, "row {row}: {xs:?}");
            assert_eq!(held.get(), looks, "row {row} looks pressed: {xs:?}");
        }
    }
    // The button is narrower than the drag, which carries it along, and is back for the next press.
    for _ in 0..2 {
        assert_eq!(
            act(7, &[(0, "0.05"), (12, "0.05"), (38, "0.05")]),
            ["press"]
        );
    }
    // The first direction keeps the drag, whatever direction the pointer takes next.
    let rest = [(40, -120, "0.05"), (40, -190, "0.05")];
    for (row, transform) in [(8, None), (9, Some("TransformRelease"))] {
        for (turn, pan) in [((44, -10), "pan 0"), ((0, -44), "pan 1")] {
            let mut steps = vec![(0, 0, "0.05"), (0, -10, "0.05"), (turn.0, turn.1, "0.05")];
            steps.extend(rest);
            let expected: Vec<_> = Some(pan).into_iter().chain(transform).collect();
            assert_eq!(drag_to(row, &steps), expected, "row {row}: {turn:?}");
            // The photo stays where the drag left it until a frame places it.
            let mut gestures = frame.controls.iter().filter(|c| c.meta.has_gesture);
            let c = gestures.nth(row as usize).unwrap();
            let widget = &mounted[&c.target].widget;
            let parent = widget.parent().and_downcast::<Fixed>().unwrap();
            parent.move_(widget, c.rect.x.into(), c.rect.y.into());
            composition::wait_for_editor_frame(&window);
        }
    }
    // Place the scaled photo’s top edge at the pointer. In local coordinates
    // GTK can round the starting point just above the photo.
    let photo = frame
        .controls
        .iter()
        .filter(|c| c.meta.has_gesture)
        .nth(4)
        .unwrap();
    let widget = &mounted[&photo.target].widget;
    let parent = widget.parent().and_downcast::<Fixed>().unwrap();
    let transform = gtk4::gsk::Transform::new()
        .translate(&gtk4::graphene::Point::new(0., 280.))
        .scale(0.8, 0.8);
    parent.set_child_transform(widget, Some(&transform));
    composition::wait_for_editor_frame(&window);
    assert_eq!(act(4, &drag), ["TransformRelease"], "scaled edge");
    // Present another frame between the button's press and release, with a reply or without one.
    let replies = Rc::new(Cell::new(0));
    for button in mounted
        .values()
        .filter_map(|n| n.widget.downcast_ref::<Button>())
    {
        let (rests, replies) = (rests.clone(), replies.clone());
        native::aim::click(button)
            .unwrap()
            .connect_pressed(move |_, _, _, _| {
                for rest in &rests {
                    let mut origin = rest.origin();
                    origin.deliveries += replies.get();
                    rest.settle(origin);
                }
            });
    }
    for (reply, dragged) in [(0, &["TransformRelease"][..]), (1, &[])] {
        replies.set(reply);
        for row in [2, 4] {
            assert_eq!(act(row, &tap), ["press"], "row {row} after {reply} replies");
            assert_eq!(act(row, &drag), dragged, "row {row} after {reply} replies");
        }
    }
    window.close();
}

const VIEWER: &str = r#"component Viewer:
  state said = ""
  state page = 1
  action turn(vx: number, vy: number, e: PanEvent):
    said = `${said}pan ${e.clause}, `
    page = 2
  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    said = `${said}photo ${x}, `
  action loaded:
    said = `${said}loaded ${page}, `
  view:
    column testId="photo" panrelease=turn transformrelease=place:
      gesture="pan(x, pointers=1..2); pan(y, pointers=1..2); photo-transform; pinch(min-delta=0); simultaneous(0, 2); simultaneous(1, 2); simultaneous(2, 3); exclusive(3, 0); exclusive(3, 1)"
      text said
      IMAGE
"#;

const PAN: GestureCommitKind = PanRelease {
    vx: 0.,
    vy: 0.,
    dx: 40.,
    dy: 0.,
    clause: 0,
};

fn transform(x: f64) -> GestureCommitKind {
    TransformRelease {
        x,
        y: 0.,
        scale: 1.,
        vx: 0.,
        vy: 0.,
        vscale: 0.,
    }
}

#[test]
fn seeded_a_photo_hears_its_transform_after_the_frame_of_its_pan() {
    // The next page has text alone, a picture to measure, or one that also reports its load.
    // The first page settles in one frame more for each.
    for (shown, picture) in [
        (1, ""),
        (2, "image `assets/${page}.png`"),
        (3, "image `assets/${page}.png` load=loaded"),
    ] {
        let picture = picture.replace(
            "`assets/${page}.png`",
            r#"(page == 1 ? "assets/1.png" : "assets/2.png")"#,
        );
        let plan = contract::compile(&VIEWER.replace("IMAGE", &picture)).unwrap();
        let host: Host = Host::boot(plan, "/", (), (), (320, 96)).unwrap();
        let photo = target(&host, "photo");
        let mut images = api::Images::default();
        if !picture.is_empty() {
            for side in [1, 2] {
                let mut bytes = Vec::new();
                let encoder = png::Encoder::new(&mut bytes, side, side);
                let mut writer = encoder.write_header().unwrap();
                writer
                    .write_image_data(&vec![0; (side * side) as usize])
                    .unwrap();
                writer.finish().unwrap();
                images.files.insert(format!("assets/{side}.png"), bytes);
            }
        }
        let mut actions = Vec::from_iter((1..=shown).map(Action::Presented));
        actions.extend([
            Action::Gesture(photo, 0, PAN),
            Action::Gesture(photo, 0, transform(40.)),
            // Another picture is ready before the frame of the pan is on the display.
            Action::Image("other".into(), 0, raster::Loaded::Small((1, 1))),
        ]);
        actions.extend((shown + 1..shown + 4).map(Action::Presented));
        // The app has had no reply of that number.
        actions.push(Action::Gesture(photo, 1, transform(80.)));
        actions.extend([Action::Presented(shown + 4), Action::End]);
        let frames = replies_showing::<true>(host, actions, Options::default(), images);
        let last = frames.last().unwrap();
        let said = Vec::from_iter(last.controls.iter().map(|c| &c.title));
        let has = |text| said.iter().any(|title| title.contains(text));
        assert!(has("pan 0") && has("photo 40,"), "{picture}: {said:?}");
        assert!(!has("80"), "{picture}: {said:?}");
        assert_eq!(has("loaded 2"), picture.contains("load="), "{said:?}");
    }
}

/// The answer to a call can change the page while the frame of the pan waits for the display.
#[test]
fn seeded_a_reply_before_the_frame_of_the_pan_ends_the_photos_contact() {
    for replies in [false, true] {
        let plan = contract::compile(&VIEWER.replace("IMAGE", "")).unwrap();
        let host: Host = Host::boot(plan, "/", (), (), (320, 96)).unwrap();
        let photo = target(&host, "photo");
        let mailbox = host.mailbox.clone();
        let actions = [Action::Presented(1), Action::Gesture(photo, 0, PAN)];
        let (frames, mut shown) = unbounded::<Result<Frame, String>>();
        let last = std::thread::scope(|scope| {
            let mut display = None;
            worker_frames(Options::default(), actions, |mut channels| {
                channels.frames = frames;
                let input = channels.input.clone();
                display = Some(scope.spawn(move || {
                    let mut next = || {
                        let frame = shown.next();
                        glib::MainContext::new().block_on(frame).unwrap().unwrap()
                    };
                    assert_eq!([next().receipt.id, next().receipt.id], [1, 2]);
                    if replies {
                        crate::answer::Answer::to(0, mailbox).give(Err("late".into()));
                        input.send(Action::Wake).unwrap();
                    }
                    input
                        .send(Action::Gesture(photo, 0, transform(40.)))
                        .unwrap();
                    input.send(Action::Presented(2)).unwrap();
                    let last = next();
                    input.send(Action::End).unwrap();
                    Vec::from_iter(last.controls.into_iter().map(|c| c.title))
                }));
                drive::<true, _>(
                    host,
                    Interactions::default(),
                    HashMap::new(),
                    api::Images::default(),
                    16.,
                    Instant::now(),
                    channels,
                    #[cfg(feature = "signed-live")]
                    None,
                )
            })
            .unwrap();
            display.unwrap().join().unwrap()
        });
        let has = |text| last.iter().any(|title| title.contains(text));
        assert!(has("pan 0"), "{last:?}");
        assert_eq!(has("photo 40,"), !replies, "{last:?}");
    }
}
