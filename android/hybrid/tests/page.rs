//! Hostless tests for the Android page bridge: the activity's start, stop and window
//! focus reach `exactPage()`'s `visibilityState` and `hasFocus`.

mod wire;

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use wire::Mirror;

const PAGE_APP: &str = r#"
type Page = { visibilityState: string, persisted: bool, hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  view:
    text(`${page.visibilityState} ${page.persisted ? "kept" : "live"} ${page.hasFocus ? "key" : "idle"}`, testId="state")
"#;

fn boot(source: &str) -> (Session, Mirror) {
    let plan = contract::compile(source).expect("compile").encode();
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));
    (session, mirror)
}

fn state(session: &mut Session, mirror: &mut Mirror) -> String {
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    let id = mirror.by_test_id("state").expect("state node");
    mirror.nodes[&id].text.clone()
}

#[test]
fn the_activity_lifecycle_reaches_visibility_state_and_focus() {
    let (mut session, mut mirror) = boot(PAGE_APP);
    assert_eq!(state(&mut session, &mut mirror), "visible live key");
    // onPause and a dialog over the window take focus; onStop hides the app.
    for (focused, hidden, expected) in [
        (false, false, "visible live idle"),
        (false, true, "hidden live idle"),
        (true, true, "hidden live idle"),
        (false, false, "visible live idle"),
        (true, false, "visible live key"),
    ] {
        assert!(session.set_window_visibility(focused, hidden, 0));
        assert_eq!(state(&mut session, &mut mirror), expected);
    }
    // A repeated sample presents nothing.
    assert!(session.set_window_visibility(true, false, 0));
    assert!(session.take_and_acknowledge_delta().is_none());
}

#[test]
fn an_app_that_reads_no_page_ignores_the_lifecycle() {
    let (mut session, _) = boot(
        r#"
component App:
  view:
    text("Hello", testId="state")
"#,
    );
    assert!(session.set_window_visibility(false, true, 0));
    assert!(session.take_and_acknowledge_delta().is_none());
}
