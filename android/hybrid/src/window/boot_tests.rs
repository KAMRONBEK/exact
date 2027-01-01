use crate::Session;
use exact_core_plan::RootSettings;
use exact_engine_api::Viewport;
use exact_plan::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[path = "boot_frame_tests.rs"]
mod frames;

#[path = "boot_launch_tests.rs"]
mod launches;

#[test]
fn each_window_reads_the_running_update_before_its_first_frame() {
    let plan = contract::compile(
        r#"type Release = { seq: number }
component App:
  resource release = exactDelivery() as shape Release
  view:
    text `Update ${release.seq}`
"#,
    )
    .unwrap()
    .encode();
    for sequence in [0, 47] {
        let mut app = super::AndroidApp::from_bytes(&plan).unwrap();
        app.release_sequence = sequence;
        for id in [1, 2] {
            let mut window = Session::new_in_app(
                &app,
                id,
                id == 1,
                false,
                "/",
                None,
                exact_engine_api::DEFAULT_VIEWPORT,
                Default::default(),
                crate::FixedMeasure,
                || {},
            )
            .unwrap();
            window.take_and_acknowledge_delta().unwrap();
            let texts = window.snapshot().tables().sides.texts;
            let expected = format!("Update {sequence}");
            assert!(
                texts.values().any(|(_, text)| text == &expected),
                "{texts:?}"
            );
        }
    }
}

#[test]
fn each_window_reads_the_last_refused_update_and_follows_a_new_one() {
    let plan = contract::compile(
        r#"type Release = { refusedReason: string, refusedSeq: number }
component App:
  resource release = exactDelivery() as shape Release
  view:
    text `Refused ${release.refusedSeq} ${release.refusedReason}`
"#,
    )
    .unwrap()
    .encode();
    let app = super::AndroidApp::from_bytes(&plan).unwrap();
    let open = |id| {
        let mut window = Session::new_in_app(
            &app,
            id,
            id == 1,
            false,
            "/",
            None,
            exact_engine_api::DEFAULT_VIEWPORT,
            Default::default(),
            crate::FixedMeasure,
            || {},
        )
        .unwrap();
        window.take_and_acknowledge_delta().unwrap();
        window
    };
    let shows = |window: &Session, expected: &str| {
        let texts = window.snapshot().tables().sides.texts;
        assert!(
            texts.values().any(|(_, text)| text.trim_end() == expected),
            "{texts:?}"
        );
    };
    shows(&open(1), "Refused 0");
    *app.refused() = ("boot".into(), 46);
    let mut window = open(2);
    shows(&window, "Refused 46 boot");
    assert!(!window.show_refusal(&app, 10));
    *app.refused() = ("content".into(), 47);
    assert!(window.show_refusal(&app, 20));
    window.take_and_acknowledge_delta().unwrap();
    shows(&window, "Refused 47 content");
}

#[test]
fn window_preferences_are_known_when_the_first_state_is_initialized() {
    let plan = contract::compile(
        r#"type Media = { prefersReducedMotion: bool, prefersColorScheme: string, orientationType: string, orientationAngle: number }
component App:
  resource media = exactViewport() as shape Media
  view:
    Intro(still=media.prefersReducedMotion, scheme=media.prefersColorScheme, position=`${media.orientationType} ${media.orientationAngle}`)
component Intro(still: bool, scheme: string, position: string):
  state launch = still
  state initial = `${position} ${scheme}`
  view:
    text `${initial}:${launch ? "still" : "animate"}`
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 844.,
        height: 390.,
        font: 16.,
    };
    let app = super::AndroidApp::from_bytes(&plan).unwrap();
    for (dark, reduced_motion, turn, expected) in [
        (true, true, 3, "landscape-secondary 270 dark:still"),
        (false, false, 4, "landscape-primary 0 light:animate"),
        (true, false, 1, "landscape-primary 90 dark:animate"),
    ] {
        let inputs = || crate::BootInputs {
            dark,
            reduced_motion,
            screen_turn: turn,
            ..Default::default()
        };
        let insets = Default::default;
        let measure = crate::FixedMeasure;
        let shared = Session::new_in_app_with_hook(
            &app,
            1,
            true,
            false,
            "/",
            None,
            inputs(),
            viewport,
            insets(),
            measure,
            || {},
            |_| Ok(()),
        );
        let alone =
            Session::boot_with_inputs(&plan, 1, viewport, insets(), crate::FixedMeasure, inputs());
        for session in [shared, alone] {
            let mut session = session.unwrap();
            session.take_and_acknowledge_delta().unwrap();
            let texts = session.snapshot().tables().sides.texts;
            assert!(
                texts.values().any(|(_, text)| text == expected),
                "{texts:?}"
            );
        }
    }
}

#[test]
fn reused_window_samples_motion_before_mounting_a_destination() {
    let plan = contract::compile(
        r#"type Media = { prefersReducedMotion: bool }
routes nav:
  home "/" Home
  detail "/detail" Detail
  notfound Home
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
component Detail:
  resource media = exactViewport() as shape Media
  view:
    Intro(still=media.prefersReducedMotion)
component Intro(still: bool):
  state launch = still
  view:
    text (launch ? "still" : "animate")
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    session.take_and_acknowledge_delta().unwrap();
    assert!(session.open_with_motion("/detail", true, 10));
    session.take_and_acknowledge_delta().unwrap();
    let texts = session.snapshot().tables().sides.texts;
    assert!(texts.values().any(|(_, text)| text == "still"), "{texts:?}");
}

#[test]
fn a_motion_change_starts_a_timer_and_a_refused_change_is_tried_again() {
    let plan = contract::compile(
        r#"type Media = { prefersReducedMotion: bool }
routes nav:
  home "/" Home
  detail "/detail" Detail
  notfound Home
component App:
  resource media = exactViewport() as shape Media
  state beat = 0
  state played = 0
  action play:
    played = played + 1
  action wait:
    beat = 100
  task autoplay when !media.prefersReducedMotion key=(100 / beat):
    every(100, play)
  view:
    main:
      button press=wait:
        text "Wait"
      outlet
component Detail:
  view:
    text "Detail"
component Home:
  view:
    text "Home"
"#,
    )
    .unwrap()
    .encode();
    let mut session = Session::boot_with_inputs(
        &plan,
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        Default::default(),
        crate::FixedMeasure,
        crate::BootInputs {
            reduced_motion: true,
            ..Default::default()
        },
    )
    .unwrap();
    let home = session.export_nav_snapshot().unwrap();
    assert!(!session.open_with_motion("/detail", false, 0));
    assert_eq!(session.export_nav_snapshot().unwrap(), home);
    let refused = session.take_error();
    assert!(session.take_error().is_empty());
    assert!(refused.contains("reduced motion refused"), "{refused}");
    assert_eq!(session.engine().viewport_sample().preferences & 1, 1);
    assert_eq!(session.next_deadline(), None);
    press(&mut session, 10);
    assert!(session.set_reduced_motion(false, 20));
    assert_eq!(session.engine().viewport_sample().preferences & 1, 0);
    assert!(session.take_error().is_empty());
    assert!(session.next_deadline().is_some());
}

#[test]
fn reduced_motion_reaches_the_first_frame_and_changes_without_a_resize() {
    let plan = contract::compile(
        r#"type Media = { prefersReducedMotion: bool }
component App:
  resource media = exactViewport() as shape Media
  view:
    text (media.prefersReducedMotion ? "still" : "animate")
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    assert!(session.set_dark(true));
    let mut sample = session.engine().viewport_sample();
    sample.preferences = 16 | 2;
    sample.safe_area.top = 24.;
    sample.keyboard_height = 210.;
    session.engine_mut().resize_with_sample(sample);
    for (reduced, expected) in [(true, "still"), (false, "animate"), (true, "still")] {
        assert!(session.set_reduced_motion(reduced, 0));
        session.take_and_acknowledge_delta().unwrap();
        let texts = session.snapshot().tables().sides.texts;
        assert!(
            texts.values().any(|(_, text)| text == expected),
            "{texts:?}"
        );
        sample.preferences = 16 | 2 | u32::from(reduced);
        assert_eq!(session.engine().viewport_sample(), sample);
        for dark in [false, true] {
            assert!(session.set_dark(dark));
            sample.preferences ^= 16;
            assert_eq!(session.engine().viewport_sample(), sample);
            session.take_and_acknowledge_delta().unwrap();
        }
        assert!(!session.set_reduced_motion(reduced, 0));
        assert!(session.take_delta().is_none());
    }
}

#[test]
fn a_mouse_that_comes_and_goes_changes_the_pointers_at_hand() {
    let plan = contract::compile(
        r#"type Pointers = { pointer: string, hover: string, anyPointer: string[], anyHover: string }
component App:
  resource v = exactViewport() as shape Pointers
  view:
    text `${v.pointer} ${v.hover} ${v.anyPointer.join(",")} ${v.anyHover}`
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    assert!(session.set_dark(true));
    // This test runs on a computer, where the mouse stays the main pointer.
    for (kinds, expected) in [
        (1, "coarse none coarse none"),
        (3, "fine hover coarse,fine hover"),
        (1, "coarse none coarse none"),
        (2, "fine hover fine hover"),
    ] {
        assert!(session.set_pointers(kinds, 0), "{expected}");
        session.take_and_acknowledge_delta().unwrap();
        let texts = session.snapshot().tables().sides.texts;
        assert!(texts.values().any(|(_, t)| t == expected), "{texts:?}");
        assert!(!session.set_pointers(kinds, 0));
        assert_eq!(session.engine().viewport_sample().preferences & 16, 16);
    }
}

#[path = "boot_screen_tests.rs"]
mod screen;

/// The page ends at the keyboard, or its bottom safe area does, and the app still learns its height.
#[test]
fn a_page_without_a_keyboard_policy_reads_the_height_of_the_keyboard() {
    let plan = contract::compile(
        r#"type Screen = { height: number, keyboardHeight: number }
component App:
  resource screen = exactViewport() as shape Screen
  view:
    text `${screen.height} and ${screen.keyboardHeight}`
"#,
    )
    .unwrap()
    .encode();
    let window = Viewport {
        width: 402.,
        height: 874.,
        font: 16.,
    };
    let bars = exact_engine_api::SafeAreaInsets {
        top: 62.,
        bottom: 34.,
        ..Default::default()
    };
    for (safe, open, closed) in [(true, "484", "778"), (false, "874", "874")] {
        let mut host = crate::Session::boot(&plan, 1, window, bars, crate::FixedMeasure).unwrap();
        for (keyboard, height) in [(0., closed), (328., open), (0., closed)] {
            let padding = host.resize_window(window, bars, keyboard, safe, 0);
            assert_eq!(padding, Some(keyboard.max(34.)));
            host.take_and_acknowledge_delta().unwrap();
            let texts = host.snapshot().tables().sides.texts;
            let shown = format!("{height} and {keyboard}");
            assert!(texts.values().any(|(_, text)| *text == shown), "{texts:?}");
            let edge = host.engine().viewport_sample().safe_area.bottom;
            assert_eq!(edge, if safe { 0. } else { keyboard.max(34.) });
        }
    }
}

#[test]
fn keyboard_policy_keeps_ime_separate_and_counts_safe_placement_once() {
    let window = Viewport {
        width: 402.,
        height: 874.,
        font: 16.,
    };
    let bars = exact_engine_api::SafeAreaInsets {
        top: 62.,
        bottom: 34.,
        ..Default::default()
    };
    for (widget, shrinks) in [
        ("resizes-content", true),
        ("resizes-visual", false),
        ("overlays-content", false),
    ] {
        let source = format!("component App\n  view\n    main interactive-widget=\"{widget}\" width=\"100%\" height=\"100%\"\n      text \"Keys\"\n");
        let plan = contract::compile(&source).unwrap().encode();
        for safe in [true, false] {
            let mut host =
                crate::Session::boot(&plan, 1, window, bars, crate::FixedMeasure).unwrap();
            for keyboard in [0., 328., 328., 0.] {
                let padding = host.resize_window(window, bars, keyboard, safe, 0).unwrap();
                assert_eq!(padding, if shrinks { keyboard.max(34.) } else { 34. });
                let sample = host.engine().viewport_sample();
                let keyboard_up = shrinks && keyboard > 0.;
                assert_eq!(sample.keyboard_height, keyboard, "{widget}");
                let expected = match (safe, keyboard_up) {
                    (true, true) => 484.,
                    (true, false) => 778.,
                    (false, true) => 546.,
                    (false, false) => 874.,
                };
                assert_eq!(sample.height, expected, "{widget} safe={safe}");
                assert_eq!(
                    sample.safe_area.bottom,
                    if safe || keyboard_up { 0. } else { 34. }
                );
                assert_eq!(sample.safe_area.top, if safe { 0. } else { 62. });
            }
            let before = host.engine().viewport_sample();
            assert_eq!(host.resize_window(window, bars, -1., safe, 0), None);
            assert_eq!(host.engine().viewport_sample(), before);
        }
    }
}

const ROUTED: &str = r#"routes nav:
  home "/" Home
  notfound Home
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
"#;

#[test]
fn a_damaged_start_reports_what_a_restore_or_a_resize_does() {
    let plan = contract::compile(ROUTED).unwrap().encode();
    let app = super::AndroidApp::from_bytes(&plan).unwrap();
    let window = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let open = |nav: Option<&[u8]>, top: f32| {
        let bars = exact_engine_api::SafeAreaInsets {
            top,
            ..Default::default()
        };
        Session::new_in_app(
            &app,
            1,
            true,
            false,
            "/",
            nav,
            window,
            bars,
            crate::FixedMeasure,
            || {},
        )
        .unwrap()
    };

    let mut fresh = open(None, 0.);
    assert_eq!(fresh.take_error(), "");
    assert!(!fresh.restore_nav_snapshot(&[1]));
    let started_nav_error = fresh.take_error();
    assert!(!started_nav_error.is_empty());
    let mut started = open(Some(&[1]), 0.);
    assert_eq!(started.take_error(), started_nav_error);
    assert_eq!(started.export_nav_snapshot(), fresh.export_nav_snapshot());

    #[cfg(exact_native)]
    {
        let bars = exact_engine_api::SafeAreaInsets {
            top: f32::NAN,
            ..Default::default()
        };
        assert!(!fresh.resize(window, bars, 0));
        let refused = fresh.take_error();
        assert!(refused.starts_with("resize refused"), "{refused}");
        let mut started = open(None, f32::NAN);
        assert_eq!(started.take_error(), refused);
        assert_eq!(
            started.engine().viewport_sample(),
            fresh.engine().viewport_sample()
        );
        let mut damaged = open(Some(&[1]), f32::NAN);
        let both = damaged.last_error().to_owned();
        assert!(
            both.contains(&refused) && both.contains(&started_nav_error),
            "{both}"
        );
        // Before the first drain a window without viewport cover applies its safe area.
        damaged.resize_window(window, bars, 0., true, 0);
        assert_eq!(damaged.take_error(), both);
        assert!(damaged.take_error().is_empty());
        assert_eq!(both.lines().count(), 1, "{both}");
    }
}

/// `ExactActivity` puts `export_nav_snapshot` in the saved instance state and boots from it.
#[test]
fn a_recreated_window_has_its_restored_values_with_or_without_routes() {
    let source = r#"component App:
  state selection = "" restore
  action choose:
    if selection == "":
      selection = "A"
    else:
      forget selection
  view:
    button (selection == "" ? "None" : selection) testId="choose" press=choose
"#;
    for routes in ["", "routes nav:\n  home \"/\"\n"] {
        let plan = contract::compile(&format!("{routes}{source}"))
            .unwrap()
            .encode();
        let app = super::AndroidApp::from_bytes(&plan).unwrap();
        let boot = |saved: Option<&[u8]>| {
            let window = Viewport {
                width: 390.,
                height: 844.,
                font: 16.,
            };
            let bars = Default::default();
            let measure = crate::FixedMeasure;
            Session::new_in_app(
                &app,
                1,
                true,
                false,
                "/",
                saved,
                window,
                bars,
                measure,
                || {},
            )
            .unwrap()
        };
        let selection =
            |session: &Session| session.engine().slot_by_name("selection").cloned().unwrap();
        let mut first = boot(None);
        assert_eq!(selection(&first), Value::str(""));
        press(&mut first, 0);
        let saved = first.export_nav_snapshot().unwrap();
        let mut again = boot(Some(&saved));
        assert_eq!(again.take_error(), "");
        assert_eq!(selection(&again), Value::str("A"));
        press(&mut again, 1);
        let cleared = again.export_nav_snapshot().unwrap();
        assert!(!cleared.windows(10).any(|part| part == b"selection="));
        assert_eq!(selection(&boot(Some(&cleared))), Value::str(""));
        assert_eq!(selection(&boot(None)), Value::str(""));
    }
}

const COUNTER: &str = r#"component App
  state count = 0 persist
  state next = count + 1
  state label = "" persist
  state enabled = false persist
  state choice: option<number> = none persist
  state items: string[2] = [] persist
  action add
    count = count + 1
    label = "🌱"
    enabled = true
    choice = some(7)
    items = ["one", "two"]
  view
    button press=add
      text `Count: ${count}`
"#;

type Store = Arc<Mutex<BTreeMap<String, String>>>;

fn preferences(store: &Store) -> Arc<dyn RootSettings> {
    let store = store.clone();
    Arc::new(super::settings::Preferences(
        move |key: &str, value: Option<&str>| {
            let mut entries = store.lock().unwrap();
            if value == Some("") {
                entries.remove(key);
                return None;
            }
            if let Some(value) = value {
                entries.insert(key.to_owned(), value.to_owned());
                return None;
            }
            entries.get(key).cloned()
        },
    ))
}

fn open(store: &Store) -> Session {
    open_with_kept(store, &contract::compile(COUNTER).unwrap(), None)
}

#[test]
fn the_displays_corner_reaches_the_first_frame_and_survives_a_window_change() {
    let plan = contract::compile(
        r#"component App:
  view:
    view width=200 height=200 viewport-fit="cover" background-color="red" border-radius="env(-exact-display-corner-radius, 7px)"
"#,
    )
    .unwrap();
    let radius = |session: &mut Session| {
        session.take_and_acknowledge_delta();
        let paints = &session.snapshot().tables().sides.paints;
        let radii: Vec<_> = paints.values().map(|(p, _)| p.top_left_x).collect();
        assert_eq!(radii.len(), 1, "{radii:?}");
        radii[0]
    };
    let mut android_11 = open_with_kept(&Store::default(), &plan, None);
    android_11.set_display_corner(None, 0);
    assert_eq!(radius(&mut android_11), 7.);

    let mut session = open_with_kept(&Store::default(), &plan, None);
    session.set_display_corner(Some(48.), 0);
    assert_eq!(radius(&mut session), 48.);
    // Every window sample sends the radius again.
    session.set_display_corner(Some(48.), 0);
    assert!(session.take_delta().is_none());
    let turned = Viewport {
        width: 844.,
        height: 390.,
        font: 16.,
    };
    session.resize_window(turned, Default::default(), 0., false, 0);
    assert_eq!(radius(&mut session), 48.);
    session.set_display_corner(Some(30.), 0);
    assert_eq!(radius(&mut session), 30.);
    session.set_display_corner(None, 0);
    assert_eq!(radius(&mut session), 7.);
    assert_eq!(session.last_error(), "");
}

fn open_with_kept(store: &Store, plan: &exact_plan::Plan, kept: Option<&[u8]>) -> Session {
    let mut app = super::AndroidApp::from_bytes(&plan.encode()).unwrap();
    app.settings = Some(preferences(store));
    let session = Session::new_in_app_with_kept(
        &app,
        1,
        true,
        false,
        "/",
        None,
        kept,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        Default::default(),
        crate::FixedMeasure,
        || {},
    )
    .unwrap();
    assert!(std::ptr::eq(
        app.app.plan().as_ref(),
        session.engine().plan()
    ));
    session
}

#[test]
fn a_saved_dial_is_in_the_first_frame() {
    let app = tempfile::tempdir().unwrap();
    let design = "forma saved\n\ndials\n  hue: number = 295  in 0..360  step=1  runtime persist\n\ntheme\n  surface.page = oklch(0.985 0.005 hue)\n";
    std::fs::write(app.path().join("app.forma"), design).unwrap();
    let entry = app.path().join("app.contract");
    let source = r#"component App:
  action pick:
    setDial("hue", 120)
  view:
    button "120" press=pick background-color="surface.page"
"#;
    std::fs::write(&entry, source).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let store = Store::default();
    let background = |session: &mut Session| {
        session.take_and_acknowledge_delta().unwrap();
        let paints = session.snapshot().tables().sides.paints;
        let mut paints = paints.values().map(|(paint, _)| paint.background_light);
        paints.find(|light| *light != 0).unwrap()
    };
    let mut first = open_with_kept(&store, &plan, None);
    assert_eq!(background(&mut first), 0xfaf9fdff);
    press(&mut first, 1);
    drop(first);
    let mut next = open_with_kept(&store, &plan, None);
    assert_eq!(background(&mut next), 0xf9fbf7ff);
}

fn press(session: &mut Session, time: u64) -> (u32, u32) {
    fn button(snap: &exact_scene::Snapshot, id: u32) -> Option<(u32, u32)> {
        let item = snap.item(id)?;
        if item.node.flags & exact_scene::flag::PRESSABLE != 0 {
            return Some((id, item.node.generation));
        }
        item.children.iter().find_map(|&child| button(snap, child))
    }
    session.take_and_acknowledge_delta();
    let snapshot = session.snapshot();
    let (id, generation) = session
        .roots()
        .iter()
        .find_map(|&root| button(snapshot, root))
        .unwrap();
    assert!(session.press(snapshot.header.revision, id, generation, time));
    (id, generation)
}

#[test]
fn a_setting_saved_in_one_window_reaches_the_other() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let plan = contract::compile(COUNTER).unwrap();
    let mut app = super::AndroidApp::from_bytes(&plan.encode()).unwrap();
    let store = Store::default();
    app.settings = Some(preferences(&store));
    let wakes = Arc::new(AtomicUsize::new(0));
    let open = |id: u64| {
        let wakes = wakes.clone();
        Session::new_in_app(
            &app,
            id,
            id == 1,
            id != 1,
            "/",
            None,
            exact_engine_api::DEFAULT_VIEWPORT,
            Default::default(),
            crate::FixedMeasure,
            move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap()
    };
    let shows = |session: &mut Session, count: u32| {
        session.take_and_acknowledge_delta().unwrap();
        let texts = session.snapshot().tables().sides.texts;
        let due = format!("Count: {count}");
        assert!(texts.values().any(|(_, text)| *text == due), "{texts:?}");
    };
    let (mut main, mut editor) = (open(1), open(2));
    shows(&mut main, 0);

    press(&mut editor, 1);
    assert_eq!(wakes.load(Ordering::SeqCst), 5);
    assert!(main.wake_window(2));
    shows(&mut main, 1);
    assert!(!main.wake_window(3));

    // A press before the wake acts on the saved value and is not dropped.
    press(&mut editor, 4);
    press(&mut main, 5);
    assert!(main.wake_window(6));
    shows(&mut main, 3);
    assert!(editor.wake_window(7));
    shows(&mut editor, 3);
}

#[test]
fn action_commands_need_their_bridges_at_boot() {
    for (command, linked, flag) in [
        (
            r#"haptic("success")"#,
            cfg!(exact_android_haptics),
            "exact_android_haptics",
        ),
        (
            r#"openURL("https://example.com")"#,
            cfg!(exact_android_open_url),
            "exact_android_open_url",
        ),
        (
            r#"share(text="Hi")"#,
            cfg!(exact_android_share),
            "exact_android_share",
        ),
        (
            "stopSounds()",
            cfg!(exact_android_canvas),
            "command.stopSounds",
        ),
    ] {
        let source = format!(
            "component App\n  action go\n    {command}\n  view\n    button \"Go\" press=go\n"
        );
        let plan = contract::compile(&source).unwrap().encode();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        let session = Session::boot(&plan, 1, viewport, Default::default(), crate::FixedMeasure);
        if linked {
            session.unwrap();
        } else {
            let error = session.err().expect("booted without a command bridge");
            assert!(error.contains(flag), "{error}");
        }
    }
}

#[cfg(exact_android_open_url)]
fn launch_window(plan: &exact_plan::Plan, attached: bool) -> Session {
    if attached {
        open_with_kept(&Store::default(), plan, None)
    } else {
        Session::boot(
            &plan.encode(),
            1,
            exact_engine_api::DEFAULT_VIEWPORT,
            Default::default(),
            crate::FixedMeasure,
        )
        .unwrap()
    }
}

/// Two commands that open another app, and what the Activity takes for them.
#[cfg(exact_android_share)]
const LAUNCH: &str = r#"openURL("https://example.com")
    share(text="Hi")"#;
#[cfg(exact_android_share)]
const LAUNCHED: [&str; 2] = ["https://example.com", "\0\0\0Hi"];

#[test]
fn root_settings_forget_removes_the_choice_across_launches() {
    let store = Store::default();
    let plan = contract::compile(
        r#"component App:
  state units = "C" persist
  action toggle:
    if units == "C":
      units = "F"
    else:
      forget units
  view:
    button units press=toggle
"#,
    )
    .unwrap();
    let launch = || open_with_kept(&store, &plan, None);
    press(&mut launch(), 1);
    let mut session = launch();
    assert_eq!(
        session.engine().slot_by_name("units"),
        Some(&Value::str("F"))
    );
    press(&mut session, 2);
    assert_eq!(
        session.engine().slot_by_name("units"),
        Some(&Value::str("C"))
    );
    assert!(store.lock().unwrap().is_empty());
    assert_eq!(
        launch().engine().slot_by_name("units"),
        Some(&Value::str("C"))
    );
}

#[test]
fn root_settings_survive_a_cold_start_before_dependent_initializers() {
    let store = Store::default();
    let mut first = open(&store);
    assert_eq!(
        first.engine().slot_by_name("count"),
        Some(&Value::Number(0.))
    );
    assert!(store.lock().unwrap().is_empty());
    press(&mut first, 1);
    assert_eq!(store.lock().unwrap()["count"], "1");
    press(&mut first, 2);
    assert_eq!(store.lock().unwrap()["count"], "2");
    drop(first);

    let second = open(&store);
    for (name, value) in [
        ("count", Value::Number(2.)),
        ("next", Value::Number(3.)),
        ("label", Value::str("🌱")),
        ("enabled", Value::Bool(true)),
        ("choice", Value::some(Value::Number(7.))),
        (
            "items",
            Value::list(vec![Value::str("one"), Value::str("two")]),
        ),
    ] {
        assert_eq!(second.engine().slot_by_name(name), Some(&value), "{name}");
    }
    assert_eq!(store.lock().unwrap().len(), 5);
}

#[test]
fn a_chosen_language_draws_the_first_frame_of_the_next_launch() {
    let tables = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../semantics/corpus/localized/texts.contract"
    );
    let launch = |store: &Store, tag: &str| {
        let source = format!("component App:\n  state first = t(\"plain\")\n  action choose:\n    setLocale(\"{tag}\")\n  view:\n    button t(\"plain\") press=choose\n");
        let plan = contract::compile_path_source(tables.as_ref(), &source).unwrap();
        let mut session = open_with_kept(store, &plan, None);
        let first = session.engine().slot_by_name("first").cloned();
        press(&mut session, 1);
        (first, store.lock().unwrap()["#locale"].clone())
    };
    let store = Store::default();
    let opened = |text| Some(Value::str(text));
    let kept = |tag: &str| format!("{tag:?}");
    assert_eq!(
        launch(&store, "fr-CA"),
        (opened("No placeholders"), kept("fr-CA"))
    );
    assert_eq!(launch(&store, ""), (opened("Sans paramètres"), kept("")));
    assert_eq!(launch(&store, ""), (opened("No placeholders"), kept("")));
}

#[test]
fn root_settings_use_the_same_preference_for_both_bound_switches() {
    let plan = contract::compile(
        r#"component App:
  state readings = false persist
  view:
    column:
      Options(bind=readings)
      Options(bind=readings)
component Options(shown: bool, setShown: action(bool)):
  bind shown = setShown
  view:
    button role="switch" aria-checked=shown press=setShown(!shown):
      text (shown ? "On" : "Off")
"#,
    )
    .unwrap();
    let store = Store::default();
    store
        .lock()
        .unwrap()
        .insert("readings".into(), "true".into());
    let check = |session: &Session, expected: &str| {
        let labels = session.snapshot().rows::<exact_scene::Text>();
        assert_eq!(labels.len(), 2);
        assert!(
            labels.values().all(|(_, label)| label == expected),
            "{labels:?}"
        );
    };
    for (before, after, saved) in [("On", "Off", "false"), ("Off", "On", "true")] {
        let mut session = open_with_kept(&store, &plan, None);
        // press acknowledges the opening frame and leaves the next delta pending.
        press(&mut session, 1);
        check(&session, before);
        session.take_and_acknowledge_delta().unwrap();
        check(&session, after);
        assert_eq!(store.lock().unwrap()["readings"], saved);
    }
}

#[test]
fn a_record_edited_through_a_binding_returns_by_field_name() {
    let source = r#"type Game = { title: string, by: string }
component App:
  state last = Game(title="none", by="nobody") persist
  view:
    Edit(bind=last)
component Edit(shown: Game, setShown: action(Game)):
  bind shown = setShown
  view:
    button press=setShown(Game(title="one", by="me")):
      text `${shown.title} ${shown.by}`
"#;
    let store = Store::default();
    let game = |title, by| Value::Record(vec![Value::str(title), Value::str(by)].into());
    let open = |source: &str| open_with_kept(&store, &contract::compile(source).unwrap(), None);
    let mut session = open(source);
    press(&mut session, 1);
    assert_eq!(
        store.lock().unwrap()["last"],
        r#"["{title:s,by:s,}",["one","me"]]"#
    );
    let kept = open(source);
    assert_eq!(kept.engine().slot_by_name("last"), Some(&game("one", "me")));
    let moved = open(&source.replace("title: string, by: string", "by: string, title: string"));
    assert_eq!(
        moved.engine().slot_by_name("last"),
        Some(&game("me", "one"))
    );
}

#[test]
fn root_settings_and_kept_answers_both_appear_on_the_first_frame() {
    use exact_core_plan::kept::{request_key, KeptImage};
    let plan = contract::compile(
        r#"type Note = {
  title: string,
}

source loadNote() -> Note:
  url "https://notes.example/note"

component App:
  state count = 0 persist
  resource note = loadNote() as shape Note else empty(title="loading") keep
  view:
    text `${note.title} ${count}`
"#,
    )
    .unwrap();
    let store = Store::default();
    store.lock().unwrap().insert("count".into(), "2".into());
    let mut image = KeptImage::default();
    let key = request_key(&plan, 0, &[]).unwrap();
    assert!(image.record(&plan, 0, key, Value::record(vec![Value::str("Note")])));
    let mut session = open_with_kept(&store, &plan, Some(&image.encode()));
    session.take_and_acknowledge_delta().unwrap();
    let texts = session.snapshot().tables().sides.texts;
    assert!(
        texts.values().any(|(_, text)| text == "Note 2"),
        "{texts:?}"
    );
}

#[test]
fn root_settings_ignore_a_damaged_slot_and_replace_it_on_the_next_edit() {
    let store = Store::default();
    store
        .lock()
        .unwrap()
        .insert("enabled".into(), "true".into());
    let oversized = format!("{}1", " ".repeat(exact_plan_observe::PERSIST_LIMIT));
    for data in ["", "garbage", "false", &oversized] {
        store
            .lock()
            .unwrap()
            .insert("count".into(), data.to_owned());
        let mut session = open(&store);
        assert_eq!(
            session.engine().slot_by_name("count"),
            Some(&Value::Number(0.))
        );
        assert_eq!(
            session.engine().slot_by_name("enabled"),
            Some(&Value::Bool(true))
        );
        assert_eq!(store.lock().unwrap()["count"], data);
        press(&mut session, 1);
        assert_eq!(store.lock().unwrap()["count"], "1");
    }
}

#[test]
fn root_settings_keep_the_last_bounded_value_after_an_oversized_write() {
    use exact_plan_observe::PERSIST_LIMIT;

    let store = preferences(&Store::default());
    let plan =
        contract::compile("component App\n  state label = \"\" persist\n  view\n    text label\n")
            .unwrap();
    let id = exact_plan::SlotsId(0);
    let limit = Value::str(&"ø".repeat((PERSIST_LIMIT - 2) / 2));
    store.save(&plan, id, &limit);
    store.save(&plan, id, &Value::str(&"ø".repeat(PERSIST_LIMIT / 2)));
    assert_eq!(store.load(&plan, id), Some(limit));
}

#[cfg(any(exact_wall_clock, not(exact_core_product)))]
#[test]
fn root_settings_and_clock_belong_to_the_opening_window() {
    let plan = contract::compile(
        r#"component App:
  state count = 0 persist
  resource wall = exactTime()
  view:
    text `${count} ${wall.timeZone} ${wall.utcOffset} ${wall.formatLocale} ${wall.epochAtZero}`
"#,
    )
    .unwrap()
    .encode();
    let mut app = super::AndroidApp::from_bytes(&plan).unwrap();
    let store = Store::default();
    store.lock().unwrap().insert("count".into(), "2".into());
    app.settings = Some(preferences(&store));
    let clock = crate::WallClockSample {
        installed_version: None,
        epoch_ms: 1_765_883_820_000.0,
        utc_offset_minutes: 480.0,
        time_zone: "Asia/Singapore".into(),
        locale: "en-SG".into(),
        format_locale: "en-SG".into(),
    };
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let inputs = || crate::BootInputs {
        wall_clock: Some(clock.clone()),
        ..Default::default()
    };
    let mut first = Session::new_in_app_with_hook(
        &app,
        1,
        true,
        false,
        "/",
        None,
        inputs(),
        viewport,
        Default::default(),
        crate::FixedMeasure,
        || {},
        |_| {
            // A second open on this thread must not take the first window's refresh baseline.
            let nested =
                Session::boot(&plan, 2, viewport, Default::default(), crate::FixedMeasure)?;
            assert_eq!(nested.wall_clock.time_zone, "UTC");
            Ok(())
        },
    )
    .unwrap();
    first.take_and_acknowledge_delta().unwrap();
    let texts = first.snapshot().tables().sides.texts;
    assert!(
        texts
            .values()
            .any(|(_, text)| text == "2 Asia/Singapore 480 en-SG 1765883820000"),
        "{texts:?}"
    );
    assert!(!first.refresh_wall_clock(clock, 0));
}

#[test]
fn style_refusal_names_the_action_and_repair_without_echoing_values() {
    for (property, repair) in [
        ("animation", "closed choice"),
        ("background-image", "closed choice"),
        ("border-width-top", "1px"),
        ("z-index", "integer"),
    ] {
        let reason = format!("Invalid `{property}` binding 7 on testId \"private\".");
        let line = crate::style_warning("show", &reason).unwrap();
        assert!(line.starts_with("show refused."));
        assert!(line.contains(property.trim_end_matches("-top")));
        assert!(line.contains(repair));
        assert!(!line.contains("private"));
        if repair == "closed choice" {
            let missing = format!(r#"{{"{property}.unreadable": 2}}"#);
            let warning = crate::style_warning("launch", &missing).unwrap();
            assert!(warning.starts_with("launch refused."));
            assert!(warning.contains(property) && warning.contains(repair));
        }
    }
    let line = crate::style_warning("a\r\n\0b", "Invalid `z-index` binding 1").unwrap();
    assert!(!line.contains(['\n', '\r', '\0']));
    assert!(crate::style_warning("launch", "style-binding.computed").is_none());
    assert!(crate::style_warning("show", "Invalid `width` binding 7").is_none());
}

#[test]
fn a_style_left_unset_at_launch_warns_with_its_repair_and_without_its_value() {
    let plan = contract::compile(
        r#"component App:
  state size = "40px" persist
  state level = 1 persist
  action change:
    size = "50px"
    level = 2
  view:
    column:
      button "Change" press=change
      view width=size height=40 z-index=level
"#,
    )
    .unwrap();
    let store = Store::default();
    for (slot, value) in [("size", "\"private\""), ("level", "0.7")] {
        store.lock().unwrap().insert(slot.into(), value.into());
    }
    let mut session = open_with_kept(&store, &plan, None);
    assert_eq!(session.unset_warnings().count(), 0, "launch logged them");
    session.next_line = 0;
    let mut warnings: Vec<_> = session.unset_warnings().collect();
    warnings.sort();
    assert_eq!(
        warnings,
        [
            "`width` left unset. Check the computed value and its units.",
            "`z-index` left unset. Use an integer or auto for z-index.",
        ]
    );
}

#[test]
fn a_self_moving_inset_settles_without_an_error() {
    use exact_engine_api::{Answered, Engine, Question, SafeAreaInsets};
    let plan = contract::compile(
        r#"component App:
  state visible = false
  action show:
    visible = true
  view:
    main width="100%" height="100%" position="relative" viewport-fit="cover":
      button "Show" testId="show" press=show
      if visible:
        view position="relative" top="var(--exact-safe-area-inset-top)" width=80 height=40
"#,
    )
    .unwrap()
    .encode();
    let window = Viewport {
        width: 402.,
        height: 874.,
        font: 16.,
    };
    let bars = SafeAreaInsets {
        top: 62.,
        ..Default::default()
    };
    let mut session = Session::boot(&plan, 1, window, bars, crate::FixedMeasure).unwrap();
    let mut sample = session.engine.viewport_sample();
    sample.safe_area = bars;
    session.engine.resize_with_sample(sample);
    session.take_and_acknowledge_delta().unwrap();
    let Answered::Node(Some(node)) = session
        .engine
        .sync(Question::Find {
            test_id: "show".into(),
        })
        .unwrap()
    else {
        panic!("missing button");
    };
    let snapshot = session.snapshot();
    let generation = snapshot.item(node).unwrap().node.generation;
    let index = session.engine.next_turn_index();
    assert!(session.press(snapshot.header.revision, node, generation, 0));
    assert_eq!(session.engine.refusal(index), None);
    assert_eq!(crate::turn_warning(&session.engine, index), None);
    assert_eq!(session.take_error(), "");
}

#[test]
fn a_refused_press_leaves_its_reason_and_an_accepted_one_leaves_none() {
    use exact_engine_api::{Answered, Engine, Question, SafeAreaInsets};
    let source = r#"component App:
  state count = 3
  state part = 0
  action divide:
    count = count / part
  action start:
    part = 1
  view:
    column:
      button "Divide" press=divide testId="divide"
      button "Start" press=start testId="start"
"#;
    let plan = contract::compile(source).unwrap().encode();
    let window = Viewport {
        width: 402.,
        height: 874.,
        font: 16.,
    };
    let bars = SafeAreaInsets::default();
    let mut session = Session::boot(&plan, 1, window, bars, crate::FixedMeasure).unwrap();
    let mut press = |test_id: &str| {
        let _ = session.take_and_acknowledge_delta();
        let question = Question::Find {
            test_id: test_id.into(),
        };
        let Answered::Node(Some(node)) = session.engine.sync(question).unwrap() else {
            panic!("missing {test_id}");
        };
        let snapshot = session.snapshot();
        let generation = snapshot.item(node).unwrap().node.generation;
        session.press(snapshot.header.revision, node, generation, 0);
        session.take_error()
    };
    assert_eq!(press("divide"), r#"NonFiniteValue { name: "count" }"#);
    assert_eq!(press("start"), "");
    assert_eq!(press("divide"), "");
}

#[test]
fn the_product_must_link_every_reachable_markup_mode() {
    for markup in [
        r#""none""#,
        r#""markdown""#,
        r#"(plain ? "none" : "markdown")"#,
    ] {
        let src = format!(
            "component App:\n  state plain = true\n  view:\n    text \"A **word**\" markup={markup}\n"
        );
        let bytes = contract::compile(&src).unwrap().encode();
        use crate::core_engine::decode_with_markdown;
        assert!(decode_with_markdown(&bytes, true).is_ok(), "{markup}");
        let reduced = decode_with_markdown(&bytes, false);
        if markup == r#""none""# {
            assert!(reduced.is_ok());
        } else {
            assert_eq!(
                reduced.err().as_deref(),
                Some("Rebuild the Android host with Markdown for this plan.")
            );
        }
    }
}

#[test]
fn restored_roles_keep_the_android_link_description() {
    for role in ["kind", "displayRole"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state kind = "button" persist
  derive displayRole = kind
  view:
    text "Details" role={role} testId="details"
"#
        ))
        .unwrap();
        let store = Store::default();
        store
            .lock()
            .unwrap()
            .insert("kind".into(), r#""link""#.into());
        let mut host = open_with_kept(&store, &plan, None);
        host.take_and_acknowledge_delta().unwrap();
        let snapshot = host.snapshot();
        assert!(
            snapshot
                .all_reading_order()
                .into_iter()
                .any(|id| snapshot.role(id) == Some(exact_scene::Role::Link)),
            "{role}"
        );
        assert!(exact_core_link::plan_uses_link_role(&plan), "{role}");
    }
}

#[cfg(all(exact_native, exact_hrefs))]
#[test]
fn a_restored_destination_selects_and_reaches_the_external_launcher() {
    for url in ["destination", "saved"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state destination = "/home" persist
  derive saved = destination
  view:
    link href={url}:
      text "Details"
"#
        ))
        .unwrap();
        let store = Store::default();
        store
            .lock()
            .unwrap()
            .insert("destination".into(), r#""https://example.com/help""#.into());
        assert!(exact_core_link::plan_uses_hrefs(&plan), "{url}");
        let mut host = open_with_kept(&store, &plan, None);
        host.take_and_acknowledge_delta().unwrap();
        let scene = host.snapshot();
        let node = scene
            .all_reading_order()
            .into_iter()
            .find(|&id| scene.role(id) == Some(exact_scene::Role::Link))
            .unwrap();
        let generation = scene.item(node).unwrap().node.generation;
        let revision = scene.header.revision;
        assert_eq!(
            host.press_or_external_href(revision, node, generation, 10)
                .as_deref(),
            Some("https://example.com/help")
        );
    }
}

#[cfg(feature = "ibex-carrier")]
#[test]
fn an_update_must_load_its_module_before_the_first_frame() {
    let plan = contract::compile(
        "component App\n  resource greeting = loadHello() as shape string else empty()\n  view\n    text greeting\n",
    ).unwrap().encode();
    let mut app = super::AndroidApp::from_bytes(&plan).unwrap();
    app.release_sequence = 1;
    let open = |source| {
        let exact_js_ibex_compile::AppEntry::Standalone(ibc) =
            exact_js_ibex_compile::compile_app_entry(source).unwrap()
        else {
            panic!("fixture has no imports");
        };
        Session::new_in_app_with_kept_and_ibc(
            &app,
            1,
            true,
            false,
            "/",
            None,
            None,
            Some(ibc),
            exact_engine_api::DEFAULT_VIEWPORT,
            Default::default(),
            crate::FixedMeasure,
            || {},
        )
    };
    let error = open(
        r#"
        export const grants = 'clock'
        if (Date.now() > 0) throw new Error('failed at load')
        export function loadHello() { return 'ok' }
    "#,
    )
    .err()
    .expect("a load failure must refuse the window");
    assert!(error.contains("failed at load"), "{error}");
    open("export function loadHello() { throw new Error('failed call') }").unwrap();
}
