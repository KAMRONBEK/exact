//! A UIKit scene goes to the background and returns (LLP 1212.003 D3).
use super::*;

const SOURCE: &str = r#"type Page = { visibilityState: string, hasFocus: bool }
component App:
  state hides = 0
  resource page = exactPage() as shape Page
  action hid:
    hides = hides + 1
  task away when page.visibilityState == "hidden" key=page.visibilityState:
    change(hid)
  view:
    text `${page.visibilityState} ${page.hasFocus} ${hides}`
"#;

fn send(session: &mut Session, focused: bool, hidden: bool) -> i32 {
    let raw = (session as *mut Session).cast();
    let sent = unsafe { crate::page::exact_session_window_visibility(raw, focused, hidden) };
    assert!(sent >= 0, "{}", session.error);
    sent
}

fn text(session: &mut Session) -> String {
    let shown = presented(session);
    String::from_utf8(shown.utf8.clone()).unwrap()
}

#[test]
fn a_scene_in_the_background_hides_the_page_and_runs_its_tasks_before_suspension() {
    let plan = contract::compile(SOURCE).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    send(&mut session, false, false);
    session.engine().unwrap().open("/").unwrap();
    assert_eq!(text(&mut session), "visible false 0");
    for (focused, hidden, shown) in [
        (true, false, &["visible true 0"][..]),
        (false, false, &["visible false 0"]),
        // The change is due at once, so the host's next wake runs it before iOS suspends the app.
        (false, true, &["hidden false 0", "hidden false 1"]),
        (false, false, &["visible false 1"]),
    ] {
        assert_eq!(send(&mut session, focused, hidden), 1);
        assert_eq!(text(&mut session), shown[0]);
        for next in &shown[1..] {
            let engine = &mut session.engine().unwrap().engine;
            let arm = engine.armed_deadline().unwrap();
            assert_eq!(engine.post_deadline(arm, 0.), Verdict::Queued);
            assert!(session.run(), "{}", session.error);
            assert_eq!(text(&mut session), *next);
        }
        assert_eq!(send(&mut session, focused, hidden), 0, "nothing changed");
        assert!(session.take().is_none());
    }
}

#[test]
fn a_scene_launched_in_the_background_opens_hidden() {
    let plan = contract::compile(SOURCE).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    assert_eq!(send(&mut session, false, true), 0, "nothing to take yet");
    session.engine().unwrap().open("/").unwrap();
    assert!(text(&mut session).starts_with("hidden false"));
}

#[cfg(target_vendor = "apple")]
#[test]
fn a_frame_reader_samples_visibility_changes_but_not_focus_changes() {
    let source = r#"type Frames = { updates: number, late: number }
component App:
  resource frames = exactFrames() as shape Frames
  view:
    text `${frames.late} of ${frames.updates}`
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    let loaded = session.engine().unwrap();
    let counter = loaded.engine.frame_counts().unwrap();
    loaded.open("/").unwrap();
    assert_eq!(text(&mut session), "0 of 0");
    counter.add(4, 1);
    assert_eq!(send(&mut session, false, false), 0);
    assert!(session.take().is_none());
    assert_eq!(send(&mut session, false, true), 1);
    assert_eq!(text(&mut session), "1 of 4");
    counter.add(2, 0);
    assert_eq!(send(&mut session, false, false), 1);
    assert_eq!(text(&mut session), "1 of 6");
    assert_eq!(send(&mut session, false, true), 0);
    counter.add(1, 1);
    assert_eq!(send(&mut session, true, false), 1);
    assert_eq!(text(&mut session), "2 of 7");
}

#[test]
fn capture_before_open_and_changes_reach_the_page_of_one_scene() {
    let plan = contract::compile(
        "type Page = { screenCaptured: bool }\ncomponent App:\n  resource page = exactPage() as shape Page\n  view:\n    text (page.screenCaptured ? \"Hidden\" : \"Ticket\")\n",
    ).unwrap().encode();
    let boot = || Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    let mut first = boot();
    let mut other = boot();
    let capture = |s: &mut Session, active| unsafe {
        crate::page::exact_session_screen_captured((s as *mut Session).cast(), active)
    };
    assert_eq!(capture(&mut first, true), 0);
    first.engine().unwrap().open("/").unwrap();
    other.engine().unwrap().open("/").unwrap();
    assert_eq!(text(&mut first), "Hidden");
    assert_eq!(text(&mut other), "Ticket");
    assert_eq!(capture(&mut first, true), 0);
    assert_eq!(capture(&mut first, false), 1);
    assert_eq!(text(&mut first), "Ticket");
    assert_eq!(capture(&mut first, true), 1);
    assert_eq!(text(&mut first), "Hidden");
    assert!(other.take().is_none());
}

#[test]
fn screen_brightness_reads_the_committed_request() {
    let plan = contract::compile(
        r#"component App
  state level = 0.25
  action next
    level = level + 0.5
  view
    column
      button "Next" press=next testId="next"
      if level <= 1
        column screenbrightness=level
          text "Ticket"
"#,
    )
    .unwrap();
    let host = exact_core_engine::HostInputs {
        viewport: host_viewport(390., 700., 17.),
        platform: Box::new(StyledFixed),
        column: exact_core_plan::StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic(host.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let engine = CoreEngine::selected(&plan, 1, host, links).unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let read = |raw| unsafe { exact_session_screen_brightness(raw) };
    presented(&mut session);
    assert_eq!(read(&session), 0.25);
    for expected in [0.75, -1.] {
        assert_eq!(pressed(&mut session, "next"), Verdict::Accepted);
        session.take();
        assert_eq!(read(&session), expected);
    }
    assert_eq!(read(ptr::null()), -1.);
}

#[test]
fn world_motion_answers_reach_the_page_through_the_session_abi() {
    use crate::window::{exact_session_answer_motion, exact_session_motion_target};

    let source = r#"component App:
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "world")
  view:
    column:
      canvas surface=world() width=80 height=48 testId="game"
      button "Shake" press=ask testId="ask"
      text (failed(answer) ? "failed" : answer ?? "waiting")
"#;
    let plan = contract::compile(source).unwrap().encode();
    for (ready, available, expected) in [
        (true, true, "granted"),
        (true, false, "unavailable"),
        (false, true, "failed"),
    ] {
        let mut session =
            Session::boot::<true>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
        presented(&mut session);
        assert_eq!(pressed(&mut session, "ask"), Verdict::Accepted);
        let raw = (&mut session as *mut Session).cast();
        let mut node = u32::MAX;
        // SAFETY: The session and the output slot live through this synchronous exchange.
        unsafe {
            assert!(exact_session_motion_target(raw, &mut node));
            assert_ne!(node, u32::MAX);
            assert!(exact_session_answer_motion(raw, ready, available));
            assert!(!exact_session_motion_target(raw, &mut node));
        }
        assert!(text(&mut session).contains(expected), "{expected}");
    }
}

#[test]
fn model_calls_keep_their_canvas_and_mutation_until_the_worker_answers() {
    use crate::window::{exact_session_answer_model, exact_session_take_model};
    let source = r#"component App:
  state open = true
  mutation shown as shape bool
  action load:
    send shown = loadModel("other", "stage", "https://example.org/fox.model")
  action clear:
    send shown = unloadModel("other", "stage")
  action leave:
    open = false
  view:
    column:
      canvas surface=world() width=80 height=48
      if open:
        canvas surface=other() width=80 height=48
      button "Load" press=load testId="load"
      button "Clear" press=clear testId="clear"
      button "Leave" press=leave testId="leave"
      text (pending(shown) ? "waiting" : failed(shown) ? "failed" : (shown ?? false) ? "loaded" : "empty")
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session = Session::boot::<true>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    presented(&mut session);
    let take = |s: &mut Session, action: &str| {
        assert_eq!(pressed(s, action), Verdict::Accepted);
        if action == "clear" {
            // Replacing a pending load leaves the same label on screen.
            assert!(s.take().is_none());
        } else {
            assert!(text(s).contains("waiting"));
        }
        let (mut node, mut generation, mut place, mut count, mut url, mut len) =
            (0, 0, ptr::null(), 0, ptr::null(), 0);
        // SAFETY: Each request owns the strings until its answer below.
        unsafe {
            let request = exact_session_take_model(
                (s as *mut Session).cast(),
                &mut node,
                &mut generation,
                &mut place,
                &mut count,
                &mut url,
                &mut len,
            );
            assert!(!request.is_null() && node != u32::MAX);
            assert_eq!(std::slice::from_raw_parts(place, count), b"stage");
            if action == "load" {
                assert_eq!(
                    std::slice::from_raw_parts(url, len),
                    b"https://example.org/fox.model"
                );
            } else {
                assert!(url.is_null());
            }
            request
        }
    };
    let answer = |s: &mut Session, request, shown| unsafe {
        exact_session_answer_model((s as *mut Session).cast(), request, shown, ptr::null(), 0)
    };
    let first = take(&mut session, "load");
    let second = take(&mut session, "clear");
    assert!(answer(&mut session, second, false));
    assert!(!answer(&mut session, first, true));
    assert!(text(&mut session).contains("empty"));
    let load = take(&mut session, "load");
    assert!(answer(&mut session, load, true));
    assert!(text(&mut session).contains("loaded"));
    let last = take(&mut session, "load");
    assert_eq!(pressed(&mut session, "leave"), Verdict::Accepted);
    presented(&mut session);
    assert!(answer(&mut session, last, true));
    assert!(text(&mut session).contains("failed"));
}

#[test]
fn a_loaded_model_lists_clips_and_posts_the_second_one_to_its_canvas() {
    use crate::window::{exact_session_answer_model, exact_session_take_model};
    let source = r#"component App:
  mutation model as shape LoadedModel
  action load:
    send model = loadModel("world", "stage", "https://example.org/moving.model")
  action play(clip: ModelClip):
    postMessage(`play ${clip.duration} ${clip.name}`, "world")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Load" press=load testId="load"
      for clip in (model?.clips ?? []) key=clip.name:
        button `${clip.name}, ${clip.duration} s` press=play(clip) testId=clip.name
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session = Session::boot::<true>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    presented(&mut session);
    assert_eq!(pressed(&mut session, "load"), Verdict::Accepted);
    let raw = (&mut session as *mut Session).cast();
    let (mut place, mut url) = (ptr::null(), ptr::null());
    unsafe {
        let request =
            exact_session_take_model(raw, &mut 0, &mut 0, &mut place, &mut 0, &mut url, &mut 0);
        assert!(!request.is_null());
        for (name, seconds) in [("Left", 0.5), ("Look up ↑", 1.25), ("Right", 2.0)] {
            crate::window::exact_session_add_model_clip(
                request,
                name.as_ptr(),
                name.len(),
                seconds,
            );
        }
        assert!(exact_session_answer_model(
            raw,
            request,
            true,
            ptr::null(),
            0
        ));
    }
    let labels = text(&mut session);
    assert!(
        labels.contains("Left, 0.5 s") && labels.contains("Look up ↑, 1.25 s"),
        "{labels}"
    );
    assert_eq!(pressed(&mut session, "Look up ↑"), Verdict::Accepted);
    let message = session
        .engine()
        .unwrap()
        .engine
        .pop_surface_message()
        .unwrap();
    assert_eq!(message.target, "world");
    assert_eq!(message.text, "play 1.25 Look up ↑");
}
