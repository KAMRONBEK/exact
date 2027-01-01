use super::*;
use crate::{Display, Held};
use display::keymap::Value;

fn focused(mode: &str) -> (Display, Vec<Out>) {
    let (mut page, out) = mount(&format!(
            "component App:\n  view:\n    canvas surface=term() inputmode=\"{mode}\" width=60 height=20\n"
        ));
    send(&mut page, Input::Down(5, 5));
    send(&mut page, Input::Up(5, 5));
    page.view.surfaces.live[0].inbox.inputs();
    (page, out)
}

#[test]
fn candidate_tracks_client_pixels_without_a_redraw() {
    let (mut page, out) = focused("text");
    let tick = page.targets().capture(Input::Tick);
    send(&mut page, Input::Resize((150, 150), 144));
    out[0].caret([8., 4., 10.]);
    let input = page.receive(tick).unwrap().unwrap();
    assert!(matches!(input, Input::Tick));
    page.dispatch(input, |_, _| panic!("unexpected redraw"))
        .unwrap();
    assert_eq!(page.view.surfaces.target().unwrap().area, [12, 6, 15]);
}

#[test]
fn enabling_text_uses_the_last_reported_cursor() {
    let (mut page, out) = focused("none");
    out[0].caret([8., 4., 10.]);
    send(&mut page, Input::Tick);
    let canvases = &mut page.view.surfaces;
    for _ in 0..2 {
        assert!(canvases.target().is_none());
        let live = &mut canvases.live[0];
        live.accepts_text(true);
        live.text.as_mut().unwrap().place(12, 30, (1.5, 1.5));
        assert_eq!(canvases.target().unwrap().area, [24, 36, 15]);
        canvases.live[0].accepts_text(false);
    }
}

#[test]
fn minimizing_retires_the_candidate_target() {
    let (mut page, out) = focused("text");
    assert!(page.view.surfaces.target().is_some());
    send(&mut page, Input::Size(0, 0));
    out[0].caret([8., 4., 10.]);
    send(&mut page, Input::Tick);
    assert!(page.view.surfaces.target().is_none());
}

#[test]
fn empty_results_cancel_only_one_open_draft() {
    use composition::Update;
    let (mut page, _out) = focused("text");
    let live = &mut page.view.surfaces.live[0];
    use windows_sys::Win32::UI::Input::Ime::{GCS_COMPSTR, GCS_RESULTSTR};
    let empty = || imm::decode(GCS_RESULTSTR, |_, _| 0);
    live.compose(empty());
    live.compose(Update {
        draft: Some("に".into()),
        ..Default::default()
    });
    live.compose(empty());
    live.compose(imm::decode(GCS_COMPSTR, |_, _| 0));
    live.compose(empty());
    let heard = live.inbox.inputs();
    assert!(
        matches!(&heard[..], [Pass::Draft(_), Pass::Commit(s)] if s.is_empty()),
        "{heard:?}"
    );
}

#[test]
fn canvas_composition() {
    use composition::Update;
    for mode in ["text", "none"] {
        let (mut page, _out) = focused(mode);
        let live = &mut page.view.surfaces.live[0];
        let inbox = live.inbox.clone();
        for draft in ["に", "日本"] {
            live.compose(Update {
                draft: Some(draft.into()),
                ..Default::default()
            });
        }
        live.compose(Update {
            result: Some("日本".into()),
            ..Default::default()
        });
        live.compose(Update {
            end: true,
            ..Default::default()
        });
        send(&mut page, key_down("KeyA"));
        let heard = inbox.inputs();
        if mode == "none" {
            assert!(matches!(&heard[..], [Pass::Key(_)]));
            continue;
        }
        assert!(
            matches!(&heard[..], [Pass::Draft(a), Pass::Draft(b), Pass::Commit(c), Pass::Key(_)] if a=="に" && b=="日本" && c=="日本"),
            "{heard:?}"
        );
        let live = &mut page.view.surfaces.live[0];
        live.compose(Update {
            draft: Some("に".into()),
            ..Default::default()
        });
        live.compose(Update {
            end: true,
            ..Default::default()
        });
        live.compose(Update {
            draft: Some("中".into()),
            ..Default::default()
        });
        #[cfg(feature = "authored-tests")]
        {
            let report = crate::authored::refusal(&page, None, Default::default(), "Cannot type.")
                .to_string();
            assert!(
                report.contains("IME draft=true") && !report.contains('中'),
                "{report}"
            );
        }
        send(&mut page, Input::BlurCanvas);
        #[cfg(feature = "authored-tests")]
        assert!(!page.view.surfaces.composing());
        assert!(
            matches!(&inbox.inputs()[..], [Pass::Draft(_),Pass::Commit(a),Pass::Draft(_),Pass::Commit(b),Pass::Key(_),Pass::Focus(false)] if a.is_empty() && b.is_empty())
        );
    }
}

#[test]
fn turning_off_text_cancels_the_draft_and_keeps_keys() {
    let (mut page, _out) = focused("text");
    let live = &mut page.view.surfaces.live[0];
    live.compose(composition::Update {
        draft: Some("中".into()),
        ..Default::default()
    });
    live.accepts_text(false);
    assert!(live.focused);
    assert!(matches!(&live.inbox.inputs()[..], [Pass::Draft(_),Pass::Commit(s)] if s.is_empty()));
    assert!(page.view.surfaces.target().is_none());
}

#[test]
fn clause_and_caret_follow_the_focused_mount() {
    use composition::Update;
    let (mut page, out) = focused("text");
    out[0].caret([8., 4., 10.]);
    send(&mut page, Input::Expose);
    let canvases = &mut page.view.surfaces;
    let inbox = canvases.live[0].inbox.clone();
    inbox.inputs();
    let target = canvases.target().unwrap();
    assert_eq!(target.area, [8, 4, 10]);
    canvases.live[0]
        .text
        .as_mut()
        .unwrap()
        .place(12, 30, (1.5, 1.5));
    assert_eq!(canvases.target().unwrap().area, [24, 36, 15]);
    canvases.edit(
        &target.focus,
        Update {
            result: Some("日".into()),
            draft: Some("🗾本".into()),
            attributes: vec![2, 2, 1],
            cursor: 2,
            ..Default::default()
        },
    );
    assert!(
        matches!(&inbox.inputs()[..], [Pass::Commit(a), Pass::Marked(b,[2,3])] if a=="日" && b=="🗾本")
    );
    send(&mut page, Input::BlurCanvas);
    send(&mut page, Input::Down(5, 5));
    send(&mut page, Input::Up(5, 5));
    let canvases = &mut page.view.surfaces;
    assert!(!Arc::ptr_eq(
        &target.focus,
        &canvases.target().unwrap().focus
    ));
    inbox.inputs();
    canvases.edit(
        &target.focus,
        Update {
            result: Some("late".into()),
            ..Default::default()
        },
    );
    send(&mut page, key_up("KeyN"));
    for value in [Value::DEAD, Value::Character('é')] {
        send(
            &mut page,
            press(("KeyE", "e"), Some(value), Held::default(), || None),
        );
        send(&mut page, key_up("KeyE"));
    }
    assert!(
        matches!(&inbox.inputs()[..],[Pass::Key(dead),Pass::Key(_),Pass::Key(letter),Pass::Key(_)] if dead.key==Value::DEAD && letter.key==Value::Character('é'))
    );
}

#[cfg(windows)]
#[test]
#[ignore = "opens a window on a private Windows desktop"]
fn canvas_window_composition() {
    let (mut page, _out) = focused("text");
    let canvases = &mut page.view.surfaces;
    let text = canvases.live[0].text.as_mut().unwrap();
    text.caret = [8., 4., 10.];
    text.place(12, 30, (1.5, 1.5));
    for (focus, update) in crate::win32::ime::replay(canvases.target().unwrap()) {
        canvases.edit(&focus, update);
    }
    let heard = canvases.live[0].inbox.inputs();
    assert!(matches!(&heard[..],[..,Pass::Draft(a),Pass::Commit(b)] if a=="に" && b=="日本"));
}

fn key_down(code: &'static str) -> Input {
    press(
        (code, "a"),
        Some(Value::Character('a')),
        Held::default(),
        || None,
    )
}
fn key_up(code: &'static str) -> Input {
    release((code, "a"), Held::default(), || false)
}

/// The cases of `aKeyHasItsLayoutTextAndModifiers` on Android.
#[test]
fn a_key_has_its_layout_text_and_modifiers() {
    const E: (&str, &str) = ("KeyE", "e");
    let none = Held::default();
    let [mut shift, mut control, mut alt, mut graph] = [none; 4];
    (shift.shift, control.control, alt.alt) = (true, true, true);
    (graph.control, graph.alt) = (true, true);
    let typed = |character| Some(Value::Character(character));
    let (enter, seven) = (("Enter", "Enter"), ("Numpad7", "7"));
    let yen = physical(0x7d << 16).unwrap();
    for (place, made, held, layout, key, flags) in [
        (E, typed('e'), none, None, Value::Character('e'), 0),
        (E, typed('E'), shift, None, Value::Character('E'), 1),
        (E, typed('é'), none, None, Value::Character('é'), 0),
        (E, Some(Value::DEAD), none, None, Value::DEAD, 0),
        // A chord types nothing, and keeps the letter of the layout.
        (E, None, control, typed('e'), Value::Character('e'), 2),
        (E, None, alt, typed('e'), Value::Character('e'), 4),
        (E, None, graph, typed('e'), Value::Character('e'), 6),
        // AltGr chose the character.
        (E, typed('€'), graph, None, Value::Character('€'), 0),
        (enter, None, control, None, Value::Name("Enter"), 2),
        (seven, None, none, None, Value::Name("Home"), 0),
        (seven, None, control, typed('7'), Value::Character('7'), 2),
        // The yen sign printed on this key is one character, though not one byte.
        (yen, typed('|'), shift, None, Value::Character('|'), 1),
    ] {
        let Input::Physical(heard) = press(place, made, held, || layout) else {
            panic!("a press is a physical key");
        };
        let code = place.0;
        let down = true;
        let expected = Key {
            code,
            key,
            flags,
            down,
        };
        assert_eq!(heard, expected);
    }
}

#[test]
fn a_release_has_the_modifiers_of_its_press() {
    let mut graph = Held::default();
    (graph.control, graph.alt) = (true, true);
    for (place, types, flags) in [
        (("KeyE", "e"), true, 0),
        // A layout without AltGr has a chord here.
        (("KeyE", "e"), false, 6),
        (("Enter", "Enter"), true, 6),
    ] {
        let Input::Physical(heard) = release(place, graph, || types) else {
            panic!("a release is a physical key");
        };
        assert_eq!(heard, Key::up(place.0, flags));
    }
}

#[test]
fn a_point_has_its_device_and_a_wheel_its_modifiers() {
    let (mut page, _) = mount(
        r#"component App:
  view:
    canvas surface=term() width=60 height=20
"#,
    );
    let mut control = Held::default();
    control.control = true;
    let none = Held::default();
    // A mouse, a finger and a pen, as Windows signs their messages.
    for (extra, kind) in [(0, 0), (0xff51_5781, 1), (0xff51_5702, 2)] {
        page.view.surfaces.live[0].inbox.inputs();
        send(&mut page, Input::Pointing(pointing(extra, control)));
        send(&mut page, Input::MouseDown(5, 5, control));
        send(&mut page, Input::Cancel);
        send(&mut page, Input::Wheel(5, 5, 48.));
        send(&mut page, Input::Pointing(pointing(extra, none)));
        send(&mut page, Input::Pan(5, 5, 48.));
        let inputs = page.view.surfaces.live[0].inbox.inputs();
        let heard = inputs.iter().filter_map(|pass| match pass {
            Pass::Point(p) => Some((p.kind, p.phase, p.flags)),
            _ => None,
        });
        let point = kind << 4 | 2;
        assert_eq!(
            heard.collect::<Vec<_>>(),
            [(0, 0, point), (0, 3, point), (1, 255, 2), (1, 255, 0)]
        );
    }
}

fn mount(source: &str) -> (Display, Vec<Out>) {
    mount_plan(contract::compile(source).unwrap())
}

#[test]
fn a_canvas_gets_the_colours_of_its_boxes_once_per_change() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.forma"),
        r#"forma t

axes
  palette = calm | vivid

dials
  hue: number = 295 in 0..360 step=1 runtime

theme
  surface.board = light-dark(#fafafa, #1e2f41)
  stripe = #123456
    when palette=vivid: #654321
  board.dot = oklch(0.54 0.11 hue)
"#,
    )
    .unwrap();
    let entry = root.path().join("app.contract");
    std::fs::write(&entry, r##"component App:
  state night = false
  action change(text: string):
    night = true
    setMode("palette", "vivid")
    setDial("hue", 40)
  view:
    column color-scheme=(night ? "dark" : "light") accent-color="#226688":
      box width=20 height=10 background-color="AccentColor"
      box width=20 height=10 background-color="surface.board"
      box width=20 height=10 background-color="stripe"
      box width=20 height=10 background-color="board.dot"
      canvas surface=board(ink=color("AccentColor"), background=color("surface.board"), stripe=color("stripe"), dot=color("board.dot"), clear=color("#00000000"), face=color("ButtonFace"), night=night) message=change width=20 height=10
      canvas surface=plain(on=true) width=20 height=10
"##).unwrap();
    let (mut page, outputs) = mount_plan(contract::compile_path(&entry).unwrap());
    assert_eq!(outputs.len(), 2);
    let plain = page.host.surface_engine().shown_surfaces();
    assert_eq!(page.view.surfaces.live[1].args, plain[0].3);
    page.view.surfaces.live[1].inbox.inputs();

    let check = |page: &Display, night: bool, expected: [u32; 4]| {
        let frame = &page.host.presented().unwrap().frame;
        use exact_gpu_surface::{Arg, Args};
        let inputs = page.view.surfaces.live[0].inbox.inputs();
        let mut packets = inputs.iter().filter_map(|input| match input {
            Pass::Args(bytes) => Some(bytes),
            _ => None,
        });
        let names = ["ink", "background", "stripe", "dot"];
        let mut declared = names.map(Arg::color).to_vec();
        declared.extend([
            Arg::color("clear"),
            Arg::color("face"),
            Arg::boolean("night"),
        ]);
        let args = Args::read("board", &declared, packets.next().unwrap()).unwrap();
        assert!(packets.next().is_none());
        assert_eq!(args.boolean("night").unwrap(), night);
        assert_eq!(args.color("clear").unwrap(), [0; 4]);
        if let Some(theme) = page.host.palette().contrast() {
            assert_eq!(args.color("face").unwrap(), theme.window.to_be_bytes());
        }
        for (i, name) in names.into_iter().enumerate() {
            let rgba = frame.pixel(5, 5 + i as i32 * 10).unwrap().rotate_left(8);
            assert_eq!(rgba, expected[i], "{name}");
            assert_eq!(args.color(name).unwrap(), rgba.to_be_bytes(), "{name}");
        }
    };
    let dark = [0x226688ff, 0x1e2f41ff, 0x654321ff, 0xa3563bff];
    check(
        &page,
        false,
        [0x226688ff, 0xfafafaff, 0x123456ff, 0x7460a7ff],
    );
    let message = page.view.surfaces.live[0].inbox.message("change".into());
    outputs[0].say(Said::Message(message));
    send(&mut page, Input::Tick);
    check(&page, true, dark);
    let window = 0x112233ff;
    page.host.set_contrast(Some(display::paint::Contrast {
        window,
        text: 0xffffffff,
        link: 0xffff00ff,
        disabled: 0x888888ff,
        button: 0,
        button_text: 0,
        highlight: 0xff00ffff,
        highlight_text: 0,
    }));
    send(&mut page, Input::Expose);
    send(&mut page, Input::Expose);
    check(&page, true, [window; 4]);
    page.host.set_contrast(None);
    send(&mut page, Input::Expose);
    check(&page, true, dark);
    assert!(page.view.surfaces.live[1].inbox.inputs().is_empty());
}

#[test]
fn a_local_accent_precedes_the_design_until_auto() {
    use exact_gpu_surface::{Arg, Args};
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.forma"),
        r#"forma t

axes
  palette = calm | vivid

theme
  AccentColor = light-dark(#0055cc, #66aaff)
  stripe = #123456
    when palette=vivid: #654321
"#,
    )
    .unwrap();
    let entry = root.path().join("app.contract");
    std::fs::write(
        &entry,
        r##"component App:
  view:
    column accent-color="#226688" -exact-mode="palette=vivid":
      box width=20 height=10 background-color="AccentColor"
      canvas surface=board(ink=color("AccentColor"), stripe=color("stripe")) width=20 height=10
      column accent-color="auto":
        canvas surface=board(ink=color("AccentColor"), stripe=color("stripe")) width=20 height=10
"##,
    )
    .unwrap();
    let (mut page, _outputs) = mount_plan(contract::compile_path(&entry).unwrap());
    for (dark, design) in [(false, 0x0055ccffu32), (true, 0x66aaffff)] {
        page.host.set_dark(dark);
        send(&mut page, Input::Expose);
        let frame = &page.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(5, 5).unwrap().rotate_left(8), design);
        for (index, ink) in [0x226688ff, design].into_iter().enumerate() {
            let bytes = &page.view.surfaces.live[index].args;
            let args =
                Args::read("board", &[Arg::color("ink"), Arg::color("stripe")], bytes).unwrap();
            assert_eq!(args.color("ink").unwrap(), ink.to_be_bytes());
            assert_eq!(args.color("stripe").unwrap(), 0x654321ffu32.to_be_bytes());
        }
    }
}

fn mount_plan(plan: exact_plan::Plan) -> (Display, Vec<Out>) {
    mount_in(Display::boot(plan, (100, 100), 96).unwrap())
}

fn mount_in<C: Sources>(mut page: Display<C>) -> (Display<C>, Vec<Out>) {
    let mut outputs = Vec::new();
    for (node, generation, name, args) in page.host.shown_surfaces().into_iter().take(4) {
        let pans = page
            .host
            .surface_engine()
            .surface_pans(node, generation)
            .unwrap_or(0);
        let (live, out) = page.view.surfaces.mount(node, generation, name, args, pans);
        page.view.surfaces.live.push(live);
        outputs.push(out);
    }
    send(&mut page, Input::Expose);
    (page, outputs)
}

fn send(page: &mut Display<impl Sources>, input: Input) {
    page.dispatch(input, |frame, _| Ok(frame)).unwrap();
}

#[cfg(feature = "canvas-capture")]
#[test]
fn reads_belong_to_one_visible_mount() {
    let (mut page, _) = mount(
            "component App:\n  view:\n    canvas surface=meter() width=60 height=20 aria-label=\"Level\"\n",
        );
    let live = &page.view.surfaces.live[0];
    let (node, generation) = (live.node, live.generation);
    assert!(page.read_canvas(node, generation.wrapping_add(1)).is_none());
    assert!(page.read_canvas(node, generation).is_some());
    send(&mut page, Input::Size(0, 0));
    assert!(page.read_canvas(node, generation).is_none());
}

#[cfg(feature = "canvas-capture")]
#[test]
fn closing_window_disconnects_pending_read() {
    let (page,_)=mount("component App:\n  view:\n    canvas surface=meter() width=60 height=20 aria-label=\"Level\"\n");
    let live = &page.view.surfaces.live[0];
    let read = page.view.surfaces.read(live.node, live.generation).unwrap();
    drop(page);
    assert!(matches!(
        read.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}

#[cfg(feature = "canvas-capture")]
#[test]
fn clip_cannot_extend_to_a_rounded_control_edge() {
    let (mut page, outputs) = mount(
        r#"component App:
  state result = "waiting"
  action save(text: string):
    captureScreenshot("meter", text, clip=DOMRect(x=40, y=0, width=20, height=10))
  action saved(e: FrameCapture):
    result = e.error == "" ? "saved" : e.error
  view:
    column:
      canvas id="meter" surface=meter() message=save capture=saved width=59.75 height=20 aria-label="Level"
      text result id="result"
"#,
    );
    let live = &page.view.surfaces.live[0];
    outputs[0].say(Said::Message(
        live.inbox.message("app:/tmp/edge.png".into()),
    ));
    let dir = tempfile::tempdir().unwrap();
    let finish = page
        .view
        .surfaces
        .writer
        .intercept(dir.path().canonicalize().unwrap());
    send(&mut page, Input::Tick);
    finish(false);
    send(&mut page, Input::Tick);
    assert_eq!(page.host.text("result").unwrap(), "IndexSizeError");
}

#[cfg(feature = "canvas-capture")]
#[test]
fn capture_after_an_edit_returns_only_to_its_mount() {
    let (mut page, outputs) = mount(
        r#"component App:
  state level = 0.4
  state result = "waiting"
  action save(text: string):
    level = 0.75
    captureScreenshot("meter", text, clip=DOMRect(x=16, y=3, width=20, height=10))
  action saved(e: FrameCapture):
    result = e.error == "" && e.width == 40 && e.height == 20 ? e.path : e.error
  view:
    column:
      canvas id="meter" surface=meter(level=level) message=save capture=saved width=60 height=20 aria-label="Level"
      text result id="result"
"#,
    );
    let live = &page.view.surfaces.live[0];
    let (node, generation) = (live.node, live.generation);
    let message = live.inbox.message("app:/tmp/meter.png".into());
    outputs[0].say(Said::Message(message));
    let dir = tempfile::tempdir().unwrap();
    let finish = page
        .view
        .surfaces
        .writer
        .intercept(dir.path().canonicalize().unwrap());
    send(&mut page, Input::Tick);
    let inputs = page.view.surfaces.live[0].inbox.inputs();
    assert!(
        matches!(inputs.as_slice(), [Pass::Args(before), Pass::Show(true), Pass::Args(after)] if before != after)
    );
    page.host
        .surface_engine()
        .surface_capture(node, generation.wrapping_add(1), "stale", [1, 1], "", "")
        .unwrap();
    page.host.settle().unwrap();
    send(&mut page, Input::Tick);
    assert_eq!(page.host.text("result").unwrap(), "waiting");
    finish(true);
    let file = std::fs::File::open(dir.path().join("tmp/meter.png")).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; 40 * 20 * 4];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (40, 20));
    for (i, pixel) in pixels.chunks_exact(4).enumerate() {
        assert_eq!(
            pixel,
            [
                if i % 40 < 28 { 10 } else { 20 },
                if i / 40 < 14 { 30 } else { 40 },
                0,
                255
            ]
        );
    }
    send(&mut page, Input::Tick);
    assert_eq!(page.host.text("result").unwrap(), "app:/tmp/meter.png");
    let denied = page.view.surfaces.live[0]
        .inbox
        .message("app:/data/meter.png".into());
    outputs[0].say(Said::Message(denied));
    send(&mut page, Input::Tick);
    finish(false);
    send(&mut page, Input::Tick);
    assert_eq!(page.host.text("result").unwrap(), "NotAllowedError");
}

#[test]
fn sampled_wheel_goes_to_the_surface_or_scrolls_the_page() {
    let (mut page, _) = mount(
        r#"component App:
  view:
    scroll height=80:
      canvas surface=first() aria-label="First" touch-action="pan-x" width=60 height=20
      canvas surface=second() aria-label="Second" touch-action="pan-y" width=60 height=20
      box height=200
"#,
    );
    for live in &page.view.surfaces.live {
        live.inbox.inputs();
    }
    for (y, offset) in [(5, 0.), (25, 12.)] {
        let turn = page.targets().capture(Input::Wheel(5, y, 12.));
        let event = page.sample(turn, &mut None, || None).unwrap();
        page.composed(event, None, |frame, batch, _| Ok((frame, batch)))
            .unwrap();
        assert_eq!(page.host.presented().unwrap().scrollers[0].offset, offset);
    }
    let lives = &page.view.surfaces.live;
    assert!(
        matches!(lives[0].inbox.inputs().as_slice(), [Pass::Point(p)] if p.kind == 1 && p.delta == [0., 12.])
    );
    assert!(lives[1].inbox.inputs().is_empty());
}

#[test]
fn records_update_the_page_and_a_refusal_keeps_the_last_value() {
    let (mut page, outputs) = mount(
        r#"type Seen = { level: number }
component App:
  resource seen = exactSurface("meter") as shape Seen
  view:
    column:
      canvas surface=meter() width=60 height=20
      text `Level ${seen.level}` testId="seen"
"#,
    );
    outputs[0].say(Said::Record(r#"{"level":42}"#.into()));
    send(&mut page, Input::Tick);
    assert_eq!(page.host.text("seen").as_deref(), Some("Level 42"));
    outputs[0].say(Said::Record(r#"{"level":"wrong"}"#.into()));
    let mut log = Vec::new();
    page.view.surfaces.drain(&mut page.host, &mut log).unwrap();
    assert_eq!(page.host.text("seen").as_deref(), Some("Level 42"));
    assert_eq!(
        String::from_utf8(log).unwrap().trim(),
        "exact: surface meter: The record does not have the shape that exactSurface reads."
    );
}

#[test]
fn control_tab_leaves_the_terminal_in_either_direction() {
    let (mut page, _) = mount(
        r#"component App:
  view:
    column:
      button "Before" height=20 testId="before"
      canvas surface=term() width=60 height=20
      button "After" height=20 testId="after"
"#,
    );
    let node = page.view.surfaces.live[0].node;
    for (shift, target) in [(false, "after"), (true, "before")] {
        send(&mut page, Input::Down(5, 25));
        send(&mut page, Input::Up(5, 25));
        let mut held = crate::Held {
            shift,
            ..Default::default()
        };
        send(&mut page, key_down("Tab"));
        send(&mut page, Input::Stroke("Tab", held, false));
        assert_eq!(page.host.focus(), Some(node));
        held.control = true;
        send(&mut page, Input::Stroke("Tab", held, false));
        assert_eq!(page.host.focus(), Some(page.host.find(target).unwrap()));
        let live = &page.view.surfaces.live[0];
        assert!(!live.focused);
        assert!(matches!(
            live.inbox.inputs().as_slice(),
            [
                ..,
                Pass::Key(Key {
                    code: "Tab",
                    down: true,
                    ..
                }),
                Pass::Key(Key {
                    code: "Tab",
                    down: false,
                    ..
                }),
                Pass::Focus(false)
            ]
        ));
    }
}

#[test]
fn a_failed_canvas_releases_the_press_and_cannot_take_focus_again() {
    let (mut page, outputs) = mount(
        r#"component App:
  view:
    column:
      canvas surface=term() width=60 height=20 tabindex=0
      button "Next" testId="next"
"#,
    );
    send(&mut page, Input::Down(5, 5));
    let node = page.view.surfaces.live[0].node;
    assert_eq!(page.host.focus(), Some(node));
    send(&mut page, key_down("KeyA"));
    outputs[0].say(Said::Failed("device lost".into()));
    for input in [
        Input::Tick,
        Input::Down(5, 5),
        Input::Stroke("Tab", Default::default(), false),
        key_down("KeyB"),
    ] {
        send(&mut page, input);
        let live = &page.view.surfaces.live[0];
        assert_ne!(page.host.focus(), Some(node));
        assert!(!live.focused && !live.captured && live.keys.is_empty() && live.last.is_none());
        assert!(live.inbox.inputs().is_empty());
    }
    assert_eq!(page.host.focus(), Some(page.host.find("next").unwrap()));
}

#[cfg(feature = "authored-tests")]
#[test]
fn a_report_outlives_the_canvas_that_failed() {
    let (mut page, outputs) = mount(
        r#"component App:
  state broken = false
  action failed(message: string):
    broken = true
  view:
    column:
      if broken:
        text "No canvas"
      else:
        canvas surface=ink() error=failed width=60 height=20
"#,
    );
    let adapter = || thread::Report {
        adapter: "SwiftShader".into(),
        ..Default::default()
    };
    let told = |page: &Display| page.view.surfaces.reports();
    assert_eq!(told(&page), serde_json::json!([]));
    outputs[0].report(adapter());
    send(&mut page, Input::Tick);
    let row = |step: &str, reason: &str| {
        serde_json::json!([
            {"name": "ink", "adapter": "SwiftShader", "step": step, "reason": reason}
        ])
    };
    assert_eq!(told(&page), row("", ""));
    assert_eq!(page.view.surfaces.ended().count(), 0);

    outputs[0].report(thread::Report {
        adapter: adapter().adapter,
        ..thread::Report::failed("fixture", "denied")
    });
    outputs[0].say(Said::Failed(r"cannot open C:\Users\me\notes.png".into()));
    send(&mut page, Input::Tick);
    send(&mut page, Input::Tick);
    assert!(page.view.surfaces.live.is_empty());
    assert_eq!(told(&page), row("fixture", "denied"));
}

#[cfg(feature = "authored-tests")]
#[test]
fn a_program_without_its_library_names_the_step() {
    let plan =
        contract::compile("component App:\n  view:\n    canvas surface=ink() width=60 height=20\n")
            .unwrap();
    let mut page = Display::boot(plan, (100, 100), 96).unwrap();
    for _ in 0..3 {
        send(&mut page, Input::Expose);
    }
    let canvases = &page.view.surfaces;
    let told = &canvases.reports()[0];
    assert_eq!(
        (&told["step"], &told["reason"]),
        (&"module".into(), &"missing".into())
    );
    assert_eq!(canvases.ended().count(), 1);
}

#[cfg(feature = "forms")]
fn editor(source: &str) -> (Display<impl Sources>, Vec<Out>) {
    struct Page;
    impl crate::Calls for Page {
        fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
            ().call(source, args, answer);
        }
    }
    impl Sources for Page {
        const NAMES: &'static [&'static str] = &[];
        const FORMS: bool = true;
    }
    let plan = contract::compile(source).unwrap();
    mount_in(Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap())
}

#[cfg(feature = "forms")]
#[test]
fn a_canvas_reply_can_move_focus_before_the_window_blurs_the_canvas() {
    let (mut page, out) = editor(
        r#"component App:
  state words = ""
  action write(message: string):
    focus("words")
  view:
    column:
      canvas surface=ink() inputmode="text" message=write width=100 height=40
      input id="words" testId="words" bind=words aria-label="Words" width=100 height=40
"#,
    );
    send(&mut page, Input::Down(5, 5));
    send(&mut page, Input::Up(5, 5));
    let live = &page.view.surfaces.live[0];
    assert_eq!(page.host.focus(), Some(live.node));
    out[0].say(Said::Message(live.inbox.message("write".into())));
    send(&mut page, Input::BlurCanvas);
    assert_eq!(page.host.focus(), Some(page.host.find("words").unwrap()));
}

#[cfg(all(feature = "authored-tests", feature = "forms"))]
#[test]
fn drag_then_focus_the_field_over_the_canvas() {
    let (mut page, _out) = editor(
        r#"component App:
  state writing = false
  state tool = false
  state words = ""
  action choose:
    tool = true
  action start(e: PointerEvent):
    writing = tool
  action end(e: PointerEvent):
    if writing:
      focus("words")
  view:
    column:
      box position="relative" width=200 height=100:
        canvas surface=ink() width=200 height=100
        box position="absolute" inset=0 tabindex=-1 testId="stage" pointerdown=start pointerup=end
        if writing:
          input id="words" testId="words" bind=words aria-label="Words" position="absolute" left=10 top=10 width=150 height=40
      button "Text" testId="Text" press=choose width=100 height=32
      text words testId="echo"
"#,
    );
    let keys = Held::default();
    let mut send = |input| {
        let message = page.targets().capture(input);
        page.deliver(message, |frame, _| Ok(frame)).unwrap();
    };
    for (x, y, drag) in [(5, 5, Some(80)), (20, 116, None), (10, 20, Some(0))] {
        send(Input::MouseDown(x, y, keys));
        if let Some(dx) = drag {
            let button = if dx == 0 {
                crate::Button::Down
            } else {
                crate::Button::Dragged
            };
            send(Input::MouseMove(x + dx, y, keys, button));
        }
        send(Input::MouseUp(x + drag.unwrap_or(0), y, keys));
        send(Input::Cancel);
    }
    let words = page.host.find("words").unwrap();
    assert_eq!(page.host.focus(), Some(words));
    // Moving the keyboard to the native child sends WM_KILLFOCUS to its parent.
    for input in [Input::BlurCanvas, Input::Cancel] {
        page.dispatch(input, |frame, _| Ok(frame)).unwrap();
    }
    let active = page.forms().active.unwrap();
    assert_eq!(active.face.field.node, words);
    assert!(!page.view.surfaces.live[0].captured);
    let mut draft = exact_windows_editor::draft::Draft::new(active.face.field, &active.published);
    let edit = page.targets().draft(draft.edit(0..0, "Ink"));
    page.deliver(edit, |frame, _| Ok(frame)).unwrap();
    assert_eq!(page.host.text("echo").unwrap(), "Ink");
}

#[cfg(feature = "authored-tests")]
#[test]
fn only_the_focused_text_canvas_receives_a_commit() {
    for (mode, accepts) in [("text", true), ("none", false)] {
        let (mut page, _) = mount(&format!(
            r#"component App:
  view:
    canvas surface=term() inputmode="{mode}" width=60 height=20
"#
        ));
        let canvases = &page.view.surfaces;
        let node = canvases.live[0].node;
        let why = canvases
            .commit(&page.host, node, "early".into())
            .unwrap_err();
        assert!(why.contains("focus"), "{why}");
        send(&mut page, Input::MouseDown(5, 5, Held::default()));
        send(&mut page, Input::MouseUp(5, 5, Held::default()));
        let canvases = &page.view.surfaces;
        let result = canvases.commit(&page.host, node, "手".into());
        if accepts {
            result.unwrap();
        } else {
            assert!(result.unwrap_err().contains("inputmode"));
        }
        let inputs = canvases.live[0].inbox.inputs();
        let edits: Vec<_> = inputs
            .iter()
            .filter_map(|i| match i {
                Pass::Commit(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(edits, if accepts { vec!["手"] } else { vec![] });
    }
}

#[test]
fn the_drawer_and_page_hear_the_same_press_and_key() {
    let (mut page, _) = mount(
        r#"component App:
  state log = ""
  action hear(key: string):
    log = `${log}${key}`
  action down(e: PointerEvent):
    log = `${log}d`
  action moved(e: PointerEvent):
    log = `${log}m`
  action up(e: PointerEvent):
    log = `${log}u`
  view:
    column:
      canvas surface=term() width=60 height=20 aria-label="Surface" keydown=hear pointerdown=down pointermove=moved pointerup=up
      text log testId="log"
"#,
    );
    let held = crate::Held::default();
    for input in [
        Input::MouseDown(5, 5, held),
        Input::MouseMove(6, 6, held, crate::Button::Down),
        Input::MouseUp(6, 6, held),
        key_down("KeyA"),
        #[cfg(feature = "tray")]
        Input::Typed('a', held, false),
        #[cfg(not(feature = "tray"))]
        Input::Stroke("a", held, false),
        key_up("KeyA"),
    ] {
        send(&mut page, input);
    }
    let inputs = page.view.surfaces.live[0].inbox.inputs();
    let [.., Pass::Point(down), Pass::Point(moved), Pass::Point(up), Pass::Key(Key { down: true, .. }), Pass::Key(Key { down: false, .. })] =
        inputs.as_slice()
    else {
        panic!("expected the drawer's pointer and key events, got {inputs:?}");
    };
    assert_eq!((down.phase, moved.phase, up.phase), (0, 1, 2));
    assert_eq!(page.host.text("log").as_deref(), Some("dmua"));
}

#[test]
fn a_fifth_canvas_reports_the_limit_without_opening_a_device() {
    let row = "      canvas surface=meter() error=failed width=10 height=10 aria-label=\"Meter\"\n";
    let source = format!(
        r#"component App:
  state reason = ""
  action failed(why: string):
    reason = why
  view:
    column:
{}      text reason testId="reason"
"#,
        row.repeat(5)
    );
    let (mut page, _) = mount(&source);
    send(&mut page, Input::Tick);
    assert!(page.host.text("reason").unwrap().contains("At most 4"));
    assert!(page.view.surfaces.live[4].ended);
    send(&mut page, Input::Down(5, 45));
    assert_eq!(page.host.focus(), None);
    assert!(!page.view.surfaces.live[4].captured);
}

#[test]
fn two_canvases_keep_their_pixels_and_input_apart() {
    let (mut page, outputs) = mount(
        r#"component App:
  state level = 1
  action heard(text: string):
    level = 3
    postMessage(text, "second")
  view:
    column:
      canvas surface=first(level=level) message=heard width=32 height=20 aria-label="First"
      canvas surface=second(level=2) width=32 height=20 aria-label="Second"
"#,
    );
    assert_eq!(outputs.len(), 2);
    let draw = |frame, _| Ok(frame);
    outputs[0].picture(1, 1, &[5, 10, 15, 255]);
    outputs[1].picture(1, 1, &[10, 20, 30, 255]);
    page.dispatch(Input::Tick, draw).unwrap();
    let frame = &page.host.presented().unwrap().frame;
    assert_eq!(frame.pixel(5, 5), Some(0xff050a0f));
    assert_eq!(frame.pixel(5, 25), Some(0xff0a141e));
    outputs[1].picture(1, 1, &[40, 50, 60, 255]);
    let tick = page.targets().capture(Input::Tick);
    page.composed(tick, None, |frame, batch, _| Ok((frame, batch)))
        .unwrap();
    let frame = &page.host.presented().unwrap().frame;
    assert_eq!(frame.pixel(5, 5), Some(0xff050a0f));
    assert_eq!(frame.pixel(5, 25), Some(0xff28323c));
    let (code, _) = physical(30 << 16).unwrap();
    assert_eq!(code, "KeyA");
    assert_eq!(physical(0x14b << 16), Some(("ArrowLeft", "ArrowLeft")));
    // The European key beside Shift, two Japanese ones, and F13.
    let codes = [86, 0x73, 0x7d, 0x64].map(|scan| physical(scan << 16).map(|key| key.0));
    let names = [Some("IntlBackslash"), Some("IntlRo"), Some("IntlYen"), None];
    assert_eq!(codes, names);
    for input in [
        Input::Down(5, 25),
        Input::Up(5, 25),
        Input::Wheel(5, 25, 48.),
        key_down(code),
        key_up(code),
    ] {
        page.dispatch(input, draw).unwrap();
    }
    let message = page.view.surfaces.live[0].inbox.message("again".into());
    outputs[0].say(Said::Message(message));
    page.dispatch(Input::Tick, draw).unwrap();
    let lives = &page.view.surfaces.live;
    let first = lives[0].inbox.inputs();
    let second = lives[1].inbox.inputs();
    let [Pass::Args(before), Pass::Show(true), Pass::Args(after)] = first.as_slice() else {
        panic!("the first surface should receive its new arguments, got {first:?}");
    };
    assert_ne!(before, after);
    let [Pass::Args(_), Pass::Show(true), Pass::Focus(true), Pass::Point(down), Pass::Point(up), Pass::Point(wheel), Pass::Key(Key { down: true, .. }), Pass::Key(Key { down: false, .. }), Pass::Message(message)] =
        second.as_slice()
    else {
        panic!("input and the reply should reach the second surface in order, got {second:?}");
    };
    assert_eq!((down.phase, down.at, up.phase), (0, [5., 5.], 2));
    assert_eq!(wheel.delta, [0., 48.]);
    assert_eq!(message, "again");
    page.dispatch(Input::Size(0, 0), draw).unwrap();
    page.dispatch(Input::Size(100, 100), draw).unwrap();
    assert!(matches!(
        page.view.surfaces.live[0].inbox.inputs().as_slice(),
        [Pass::Show(false), Pass::Show(true)]
    ));
    outputs[1].say(Said::Failed("device lost".into()));
    page.dispatch(Input::Tick, draw).unwrap();
    page.dispatch(key_down(code), draw).unwrap();
    assert!(page.view.surfaces.live[1].inbox.inputs().is_empty());
}

#[test]
fn board_and_boxes_contrast_with_the_desktop_or_design_accent() {
    use exact_gpu_surface::{Arg, Args};
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.forma"),
        "forma t\n\ntheme\n  AccentColor = light-dark(#ffcc00, #0055cc)\n",
    )
    .unwrap();
    let entry = root.path().join("app.contract");
    let source = r#"component App:
  view:
    column:
      box width=20 height=10 background-color="AccentColor"
      box width=20 height=10 background-color="AccentColorText"
      canvas surface=board(background=color("AccentColor"), dot=color("AccentColorText")) width=20 height=10
"#;
    std::fs::write(&entry, source).unwrap();
    for design in [false, true] {
        let (mut page, _outputs) = if design {
            mount_plan(contract::compile_path(&entry).unwrap())
        } else {
            mount(source)
        };
        for (dark, accent, dot) in [
            (true, 0x0055ccffu32, 0xffffffffu32),
            (false, 0xffcc00ff, 0x000000ff),
        ] {
            if design {
                page.host.set_dark(dark);
            }
            let desktop = if design { 0x9141acff } else { accent };
            page.host
                .set_desktop(display::paint::Desktop::Accent(Some(desktop)));
            send(&mut page, Input::Tick);
            let frame = &page.host.presented().unwrap().frame;
            let args = Args::read(
                "board",
                &[Arg::color("background"), Arg::color("dot")],
                &page.view.surfaces.live[0].args,
            )
            .unwrap();
            for (name, y, expected) in [("background", 5, accent), ("dot", 15, dot)] {
                assert_eq!(
                    frame.pixel(5, y).unwrap().rotate_left(8),
                    expected,
                    "{name}"
                );
                assert_eq!(args.color(name).unwrap(), expected.to_be_bytes(), "{name}");
            }
        }
    }
}
