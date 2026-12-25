//! A real pointer on a gesture and a button, one inside the other.
use super::*;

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
      column width=240 height=60 gesture="swipe(both, knee=40, commit=110)" swipeleft=act swiperight=act
        button "Inside a swipe" press=act appearance="none" width=240 height=60
      column width=240 height=60 gesture="photo-transform; tap(taps=2); simultaneous(0, 1)" transformrelease=place dblclick=act
        button "Inside a photo" press=act appearance="none" width=240 height=60
"#;

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_gesture_inside_a_button_takes_its_press() {
    let host: Host =
        Host::boot(contract::compile(SOURCE).unwrap(), "/", (), (), (240, 300)).unwrap();
    let mut frames = replies_with::<true>(host, [Action::End], Options::default());
    let frame = frames.swap_remove(0);
    let receipt = Rc::new(Cell::new(frame.receipt));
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
            gesture::attach(c, &native.widget, tx.clone(), receipt.clone()).unwrap();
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
    // Each step moves the pointer along the row and then waits.
    let act = |row: i32, steps: &[(i32, &str)]| {
        let mut run = std::process::Command::new("xdotool");
        run.args(["search", "--onlyvisible", "--name", &title]);
        let y = (origin.1 + row * 60 + 40).to_string();
        for (i, (x, wait)) in steps.iter().enumerate() {
            let x = (origin.0 + 100 + x).to_string();
            run.args(["mousemove", "--window", "%1", &x, &y]);
            if i == 0 {
                run.args(["mousedown", "1"]);
            }
            run.args(["sleep", wait]);
        }
        let mut child = run.args(["mouseup", "1"]).spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            composition::wait_for_editor_frame(&window);
        }
        for _ in 0..5 {
            composition::wait_for_editor_frame(&window);
        }
        let pressed = |n: &Native| n.widget.state_flags().contains(gtk4::StateFlags::ACTIVE);
        assert!(!mounted.values().any(pressed), "row {row} stays pressed");
        rx.try_iter()
            .map(|action| match action {
                Action::Press(_) | Action::Click(..) => "press".into(),
                Action::Gesture(_, _, kind) => {
                    let kind = format!("{kind:?}");
                    kind.split(' ').next().unwrap().to_owned()
                }
                _ => "other".into(),
            })
            .collect::<Vec<_>>()
    };
    let tap = [(0, "0.05")];
    let drag = [(0, "0.05"), (12, "0.05"), (30, "0.05"), (70, "0.05")];
    let cases: [(i32, &[(i32, &str)], &[&str]); 16] = [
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
        (3, &drag, &["SwipeRight"]),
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
    // Place the scaled photo’s top edge at the pointer. In local coordinates
    // GTK can round the starting point just above the photo.
    let photo = frame
        .controls
        .iter()
        .rev()
        .find(|c| c.meta.has_gesture)
        .unwrap();
    let widget = &mounted[&photo.target].widget;
    let parent = widget.parent().and_downcast::<Fixed>().unwrap();
    let transform = gtk4::gsk::Transform::new()
        .translate(&gtk4::graphene::Point::new(0., 280.))
        .scale(0.8, 0.8);
    parent.set_child_transform(widget, Some(&transform));
    composition::wait_for_editor_frame(&window);
    assert_eq!(act(4, &drag), ["TransformRelease"], "scaled edge");
    // Present another frame between the button's press and release.
    for button in mounted
        .values()
        .filter_map(|n| n.widget.downcast_ref::<Button>())
    {
        let shown = receipt.clone();
        native::aim::click(button)
            .unwrap()
            .connect_pressed(move |_, _, _, _| {
                let mut next = shown.get();
                next.id += 1;
                shown.set(next);
            });
    }
    for row in [2, 4] {
        let before = receipt.get().id;
        let actions = act(row, &tap);
        assert_eq!(receipt.get().id, before + 1);
        assert_eq!(actions, ["press"], "row {row} after a frame");
        assert!(
            act(row, &drag).is_empty(),
            "row {row} committed a stale drag"
        );
    }
    window.close();
}
