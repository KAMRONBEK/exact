use crate::{window::AndroidApp, BootInputs, FixedMeasure, Session};
use exact_engine_api::Viewport;
use exact_scene::flag;

const APP: &str = r##"
component App
  state scheme = "light"
  action pick(next: string)
    scheme = next
    setScheme(next)
  action dark
    setScheme("dark")
  view
    column background-color="light-dark(#ffffff, #000000)"
      button press=dark
        text "Dark"
      button press=pick("dark")
        text "Pick dark"
      button press=pick("light")
        text "Pick light"
      button press=pick("system")
        text "Pick system"
      text scheme color="light-dark(#111111, #eeeeee)"
"##;
const DARK: usize = 0;
const PICK_DARK: usize = 1;
const PICK_LIGHT: usize = 2;
const PICK_SYSTEM: usize = 3;

fn app() -> AndroidApp {
    compile(APP)
}

fn compile(source: &str) -> AndroidApp {
    AndroidApp::from_bytes(&contract::compile(source).unwrap().encode()).unwrap()
}

fn open(app: &AndroidApp, id: u64, wake: impl Fn() + Send + Sync + 'static) -> Session {
    open_in(app, id, false, wake)
}

fn open_in(
    app: &AndroidApp,
    id: u64,
    dark: bool,
    wake: impl Fn() + Send + Sync + 'static,
) -> Session {
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let inputs = BootInputs {
        dark,
        ..Default::default()
    };
    Session::new_in_app_with_hook(
        app,
        id,
        id == 1,
        false,
        "/",
        None,
        inputs,
        viewport,
        Default::default(),
        FixedMeasure,
        wake,
        |_| Ok(()),
    )
    .unwrap()
}

fn press(session: &mut Session, button: usize) {
    let snapshot = session.snapshot();
    let node = snapshot
        .all_reading_order()
        .into_iter()
        .filter_map(|id| snapshot.item(id))
        .filter(|item| item.node.flags & flag::PRESSABLE != 0)
        .nth(button)
        .unwrap()
        .node;
    assert!(session.press(
        session.snapshot().header.revision,
        node.node,
        node.generation,
        0
    ));
}

/// The bytes after the revision header, which hold every colour of a whole delta.
fn colours(session: &mut Session) -> Option<Vec<u8>> {
    let delta = session.take_and_acknowledge_delta()?;
    assert_eq!(delta[12], 1, "a scheme change repaints the whole scene");
    Some(delta[13..].to_vec())
}

#[test]
fn set_scheme_overrides_the_system_until_the_app_returns_to_it() {
    let app = app();
    let mut session = open(&app, 1, || {});
    let light = colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(false));
    assert_eq!(session.take_scheme(), None);

    // No state changes here, so the command alone must repaint.
    press(&mut session, DARK);
    let dark = colours(&mut session).expect("setScheme(\"dark\") repaints");
    assert_ne!(light, dark);
    assert_eq!(session.take_scheme(), Some(true));

    // The system may change under the override without showing through.
    for system in [true, false, true] {
        assert!(session.set_dark(system));
        assert!(!session.set_dark(system));
        assert!(session.take_and_acknowledge_delta().is_none());
        assert_eq!(session.take_scheme(), None);
    }

    // State and scheme change in one delta.
    press(&mut session, PICK_LIGHT);
    assert_eq!(colours(&mut session).unwrap(), light);
    assert_eq!(session.take_scheme(), Some(false));
    assert!(session.take_and_acknowledge_delta().is_none());

    press(&mut session, PICK_SYSTEM);
    colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(true), "the system is dark now");
    assert!(session.set_dark(false));
    colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(false));
}

#[test]
fn a_task_may_set_the_scheme_without_changing_the_scene() {
    let app = compile(&APP.replace(
        "  view\n",
        "  task later mount\n    after(50, dark)\n  view\n",
    ));
    let mut session = open(&app, 1, || {});
    session.set_test_clock_ms(0.);
    let light = colours(&mut session).unwrap();
    session.take_scheme();

    let due = session.next_deadline().unwrap();
    session.set_test_clock_ms(50.);
    assert_eq!(
        session.wake_deadline(due.token, 50),
        crate::WakeOutcome::Ran
    );
    let dark = colours(&mut session).expect("the task's setScheme repaints");
    assert_ne!(light, dark);
    assert_eq!(session.take_scheme(), Some(true));
}

#[test]
fn a_scheme_chosen_during_a_flight_waits_for_the_next_delta() {
    let app = app();
    let mut session = open(&app, 1, || {});
    colours(&mut session).unwrap();
    session.take_scheme();
    press(&mut session, PICK_DARK);
    session.take_delta().unwrap();
    assert_eq!(session.take_scheme(), Some(true));

    app.app.set_app_scheme(2, 1);
    assert!(session.take_delta().is_none());
    assert_eq!(session.take_scheme(), None, "the delta in flight is dark");
    assert!(session.acknowledge_in_flight());
    colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(false));

    // The system's scheme waits in the same way.
    press(&mut session, PICK_SYSTEM);
    session.take_delta().unwrap();
    assert!(session.set_dark(true));
    assert_eq!(session.take_scheme(), None, "the delta in flight is light");
    assert!(session.acknowledge_in_flight());
    colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(true));
}

#[test]
fn a_viewport_reader_keeps_reading_the_system_scheme() {
    let app = compile(&APP
        .replace(
            "component App\n",
            "type Media = { prefersColorScheme: string }\ncomponent App\n  resource vp = exactViewport() as shape Media\n",
        )
        .replace("text scheme color", "text `system ${vp.prefersColorScheme}` color"));
    let mut session = open(&app, 1, || {});
    let light = colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(false));
    let reads = |bytes: &[u8], system: &str| {
        let text = format!("system {system}");
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    };
    assert!(reads(&light, "light"));

    press(&mut session, DARK);
    let dark = colours(&mut session).unwrap();
    assert!(reads(&dark, "light"));
    assert_eq!(session.take_scheme(), Some(true));

    // Only the text changes, because the app still draws in dark.
    assert!(session.set_dark(true));
    let delta = session.take_and_acknowledge_delta().unwrap();
    assert!(reads(&delta, "dark"));
    assert_eq!(delta[12], 0, "nothing is recoloured");
    assert_eq!(session.take_scheme(), None);

    press(&mut session, PICK_SYSTEM);
    assert_eq!(session.take_and_acknowledge_delta(), None);
    assert!(session.set_dark(false));
    assert_eq!(colours(&mut session).unwrap(), light);
    assert_eq!(session.take_scheme(), Some(false));
}

#[test]
fn a_window_opened_in_the_dark_follows_the_system_from_there() {
    let app = app();
    let mut light = open(&app, 1, || {});
    let mut dark = open_in(&app, 2, true, || {});
    let light = colours(&mut light).unwrap();
    let night = colours(&mut dark).unwrap();
    assert_ne!(light, night);
    assert_eq!(dark.take_scheme(), Some(true));
    assert!(!dark.set_dark(true));

    press(&mut dark, PICK_LIGHT);
    let picked = colours(&mut dark).unwrap();
    assert_eq!(dark.take_scheme(), Some(false));
    press(&mut dark, PICK_SYSTEM);
    assert_ne!(colours(&mut dark).unwrap(), picked);
    assert_eq!(dark.take_scheme(), Some(true));
}

#[test]
fn every_window_of_the_app_draws_in_the_chosen_scheme() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let app = app();
    let wakes = Arc::new(AtomicUsize::new(0));
    let woken = wakes.clone();
    let mut first = open(&app, 1, || {});
    let mut second = open(&app, 2, move || {
        woken.fetch_add(1, Ordering::SeqCst);
    });
    let light = colours(&mut first).unwrap();
    assert_eq!(colours(&mut second).unwrap(), light);

    press(&mut first, DARK);
    let dark = colours(&mut first).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    assert_eq!(colours(&mut second).unwrap(), dark);
    assert_eq!(second.take_scheme(), Some(true));

    // A window opened later starts in the chosen scheme.
    let mut third = open(&app, 3, || {});
    assert_eq!(colours(&mut third).unwrap(), dark);
    assert_eq!(third.take_scheme(), Some(true));
}

#[test]
#[cfg(exact_dynamic_colours)]
fn a_new_palette_reaches_the_window_with_the_scene() {
    let app = app();
    let mut session = open(&app, 1, || {});
    colours(&mut session).unwrap();
    session.take_scheme();
    assert!(session.set_dynamic_palette(&[-1; 24]).unwrap());
    assert_eq!(session.take_scheme(), None);
    colours(&mut session).unwrap();
    assert_eq!(session.take_scheme(), Some(false));
    assert!(!session.set_dynamic_palette(&[-1; 24]).unwrap());
    assert_eq!(session.take_scheme(), None);
}
