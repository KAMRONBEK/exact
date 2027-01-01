use super::*;
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

const SOURCE: &str = r#"component App
  state trace = ""
  state blocked = false
  action mark(name: string)
    trace = trace + name
  action tick
    trace = trace + "T"
  action block
    trace = trace + "X"
    blocked = true
  action typed(value: string)
    trace = trace + "I"
  action keyed(key: string)
    trace = trace + "K"
  task alarm mount
    after(5, tick)
  view
    column
      image "symbol:star"
      text `${trace}`
      button "A" press=mark("A") testId="a"
      button "B" press=mark("B") testId="b"
      button "Block" press=block testId="block"
      input type="search" aria-label="Field" input=typed keydown=keyed blur=mark("L") cancel=mark("C") disabled=blocked testId="field"
"#;

struct Clocked {
    session: ImageSession,
    shown: ShownIdentity,
    time: Rc<Cell<f64>>,
    /// Asking the engine for a node would run the inputs that wait in it.
    nodes: BTreeMap<String, Node>,
    /// Posts to the engine instead of the image session, as a host without images does.
    direct: bool,
}

impl Clocked {
    fn new(source: &str, direct: bool) -> Self {
        let plan = contract::compile(source).unwrap().encode();
        let mut session = test_session(&plan, |engine| {
            engine.install_field_policy();
            engine.install_key_receiver();
            engine.select_dialog_commands().unwrap();
        });
        session.publish();
        let shown = unsafe { *Box::from_raw(capture(&mut session)) };
        let time = Rc::new(Cell::new(0.));
        let read = time.clone();
        let engine = &mut session.base.engine().unwrap().engine;
        engine.live_clock(Box::new(move || read.get()));
        let mut host = Self {
            session,
            shown,
            time,
            nodes: BTreeMap::new(),
            direct,
        };
        host.name_nodes(source);
        host
    }

    /// Learns the node of each `testId` of the source that is on the page now.
    fn name_nodes(&mut self, source: &str) {
        for rest in source.split("testId=\"").skip(1) {
            let name = rest.split('"').next().unwrap();
            let test_id = name.into();
            let found = self.engine().sync(Question::Find { test_id });
            if let Ok(Answered::Node(Some(node))) = found {
                self.nodes.insert(name.into(), node);
            }
        }
    }

    fn engine(&mut self) -> &mut CoreEngine {
        &mut self.session.base.engine().unwrap().engine
    }

    fn target(&self, name: &str) -> Target {
        let (node, shown) = (self.nodes[name], self.session.images.producer.snapshot());
        let generation = shown.item(node).unwrap().node.generation;
        Target::new(shown.header.revision, node, generation)
    }

    fn post(&mut self, at: f64, name: &str, event: impl FnOnce(Target) -> Event) {
        self.time.set(at);
        let mut target = self.target(name);
        if self.direct {
            let shown = self.shown;
            target.revision = self.session.images.inner_revision(target.revision).unwrap();
            let posted =
                self.engine()
                    .post_shown(shown, target.revision, target.generation, event(target));
            return assert_eq!(posted, Verdict::Queued);
        }
        let raw = (&mut self.session as *mut ImageSession).cast();
        let mut queued = false;
        let shown = self.shown;
        let accepted = unsafe {
            match event(target) {
                Event::Press { .. } => exact_images_press(raw, &target, &shown, &mut queued),
                Event::Text { text, .. } => {
                    exact_images_text(raw, &target, &shown, text.as_ptr(), text.len(), &mut queued)
                }
                Event::Native { kind, value, .. } => exact_images_native(
                    raw,
                    &target,
                    &shown,
                    kind as u32,
                    0,
                    value.as_ptr(),
                    value.len(),
                    &mut queued,
                ),
                _ => unreachable!(),
            }
        };
        assert!(accepted && queued);
    }

    fn present(&mut self, open: &[Node]) {
        self.session.present_dialogs(open, &[]);
    }

    /// Runs every waiting input at `at` and returns what the actions did, in order.
    fn finish(&mut self, at: f64) -> String {
        self.time.set(at);
        self.session.drain(&mut false).unwrap();
        let trace = self.engine().state(&["trace".into()]).unwrap();
        trace[0].trim_matches('"').into()
    }
}

fn press(target: Target) -> Event {
    Event::Press { node: target.node }
}

fn native(kind: NativeEvent) -> impl FnOnce(Target) -> Event {
    move |target| Event::Native {
        target,
        kind,
        request: 0,
        value: String::new(),
    }
}

#[test]
fn a_waiting_input_keeps_its_arrival_among_timers_and_later_inputs() {
    for direct in [true, false] {
        // Each input runs once, on its side of the timer that is due at 5.
        let mut host = Clocked::new(SOURCE, direct);
        host.post(2., "a", press);
        host.post(3., "field", |t| Input::Key.event(t));
        host.post(4., "field", |t| Input::Text.event(t));
        host.post(7., "b", press);
        assert_eq!(host.finish(10.), "AKITB", "direct={direct}");

        // An input that goes straight to the engine while another waits runs after it.
        let mut host = Clocked::new(SOURCE, direct);
        host.post(2., "a", press);
        let node = host.target("b").node;
        host.time.set(7.);
        host.engine().post(Event::Press { node });
        assert_eq!(host.finish(10.), "ATB", "direct={direct}");
    }
}

#[test]
fn leaving_a_live_field_is_heard_after_an_earlier_press_disables_it() {
    for direct in [true, false] {
        for (kind, trace) in [
            (NativeEvent::Blur, "XL"),
            (NativeEvent::RequestClose, "XC"),
            (NativeEvent::Key, "X"),
        ] {
            let mut host = Clocked::new(SOURCE, direct);
            host.post(1., "block", press);
            if kind == NativeEvent::Key {
                host.post(2., "field", |t| Input::Key.event(t));
            } else {
                host.post(2., "field", native(kind));
            }
            assert_eq!(host.finish(3.), trace, "{kind:?} direct={direct}");
        }
    }
}

#[test]
fn a_press_is_dropped_when_a_due_timer_covers_its_button() {
    let source = r#"routes nav
  home "/"
    edit "/edit" modal detents="medium"
component App
  state trace = "!"
  action mark(name: string)
    trace = trace + name
  action cover
    trace = trace + "T"
    nav = push(nav, "/edit")
  task alarm mount
    after(5, cover)
  view
    main width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}`
          image "symbol:star"
          if e.name == "home"
            button "A" press=mark("A") testId="a"
"#;
    for direct in [true, false] {
        for (at, trace) in [(4., "!AT"), (6., "!T")] {
            let mut host = Clocked::new(source, direct);
            host.post(at, "a", press);
            host.time.set(10.);
            let (mut publish, mut delivered) = (false, at >= 5.);
            assert!(host.session.run_shown(&mut publish, &mut delivered));
            assert!(publish);
            assert_eq!(delivered, at < 5.);
            if let Some(arm) = host.engine().armed_deadline() {
                host.engine().post_deadline(arm, 10.);
            }
            assert_eq!(host.finish(10.), trace, "at={at} direct={direct}");
        }
    }
}

#[test]
fn a_waiting_close_ends_only_its_own_opening_of_a_bound_dialog() {
    let source = r#"component App
  state trace = ""
  state item: string? = none
  action ask(name: string)
    item = some(name)
  action clear
    item = none
  action finish
    trace = trace + (match item { case some(name) => name, case none => "" })
  view
    column
      image "symbol:star"
      button "One" press=ask("1") testId="one"
      button "Two" press=ask("2") testId="two"
      button "None" press=clear testId="none"
      dialog bind=item id="ask" close=finish testId="ask"
        text "Ask"
"#;
    for direct in [true, false] {
        let mut host = Clocked::new(source, direct);
        let dialog = host.target("ask").node;
        host.post(1., "one", press);
        host.finish(1.);
        host.session.publish();
        host.present(&[dialog]);
        host.post(2., "none", press);
        host.post(2., "two", press);
        host.finish(2.);
        host.session.publish();
        // The host closes the first opening and presents the second before the close has run.
        host.present(&[]);
        host.post(3., "ask", native(NativeEvent::Close));
        host.present(&[dialog]);
        assert_eq!(host.finish(3.), "", "direct={direct}");
        host.present(&[]);
        host.post(4., "ask", native(NativeEvent::Close));
        assert_eq!(host.finish(4.), "2", "direct={direct}");
    }
}

#[test]
fn a_native_callback_can_follow_a_publication_that_kept_its_control() {
    let mut host = Clocked::new(SOURCE, false);
    let field = host.target("field");
    host.post(1., "a", press);
    assert_eq!(host.finish(1.), "A");
    host.session.publish();
    let current = host.target("field");
    assert!(current.revision > field.revision);
    let mut stale = current;
    stale.generation += 1;
    host.session.base.record(Err("earlier failure".into()));
    for target in [stale, field] {
        let mut queued = false;
        assert!(host.session.post_judged(
            host.shown,
            target,
            native(NativeEvent::Blur)(target),
            false,
            &mut queued,
        ));
        let mut ran = false;
        if queued {
            assert!(host.session.run_shown(&mut ran, &mut false));
        }
        assert_eq!(ran, target == field);
        if target == stale {
            assert_eq!(host.session.base.image_error(), "earlier failure");
        }
    }
    assert_eq!(host.finish(2.), "AL");
}

#[test]
fn an_input_from_a_refused_image_frame_reaches_no_control() {
    for (name, input) in [
        ("a", press as fn(Target) -> Event),
        ("field", |t| Input::Text.event(t)),
        ("field", |t| Input::Key.event(t)),
    ] {
        let mut host = Clocked::new(SOURCE, false);
        host.post(1., "b", press);
        assert_eq!(host.finish(1.), "B");
        let revision = unsafe { *Box::from_raw(host.session.take(false).cast::<Revision>()) };
        let h = revision.header;
        // The input waits while the host refuses the frame that it came from.
        host.post(2., name, input);
        let lost = host.target(name);
        assert_eq!(lost.revision, h.revision);
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        let engine = &mut host.session.base.engine().unwrap().engine;
        assert_eq!(host.session.images.refuse(engine, ack), Verdict::Accepted);
        host.session.publish();
        assert_eq!(host.finish(3.), "B", "{name}");
        host.post(4., name, input);
        assert_eq!(host.finish(4.).len(), 2, "{name}");
    }
}

/// An input is parked with what the engine knew when it was posted: the visit that a Back is meant
/// for, and the account that was signed in.
fn detail() -> Clocked {
    let source = r#"routes nav
  home "/"
    detail "/detail"
      extra "/extra"
component App
  state trace = ""
  action open(url: string)
    trace = trace + "O"
    nav = push(nav, url)
  action mark
    trace = trace + "A"
  view
    main width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}`
          image "symbol:star"
          if e.name == "home"
            button "Detail" press=open("/detail") testId="detail"
            button "Mark" press=mark testId="mark"
          else
            button "Extra" press=open("/extra") testId="extra"
            button "Act" press=mark testId="act"
"#;
    let mut host = Clocked::new(source, false);
    host.post(1., "detail", press);
    assert_eq!(host.finish(1.), "O");
    let url = host.session.base.engine().unwrap().url().to_string();
    assert_eq!(url, "/detail");
    host.session.publish();
    host.name_nodes(source);
    host
}

#[cfg(any(exact_back_fence, exact_dialogs))]
#[test]
fn an_input_that_waits_behind_a_fenced_back_leaves_the_back_its_visit() {
    let mut host = detail();
    let visit = host.engine().back_top_visit().unwrap();
    host.post(2., "extra", press);
    assert_eq!(host.engine().post_back_fenced(Some(visit)), Verdict::Queued);
    // This press waits, and takes the Back before it out of the engine's queue.
    host.post(3., "act", press);
    assert_eq!(host.session.pending.len(), 3);
    assert_eq!(host.finish(4.), "OO", "the new page covers the last button");
    // The person asked to leave the detail page, which is no longer on top.
    let url = host.session.base.engine().unwrap().url().to_string();
    assert_eq!(url, "/extra");
}

#[test]
fn an_input_that_waits_across_a_sign_out_is_dropped() {
    for signs_out in [false, true] {
        let plan = contract::compile(SOURCE).unwrap();
        let app = exact_core_engine::ExactApp::new(plan);
        let mut host = Clocked::new(SOURCE, false);
        host.engine().attach_app(app.clone(), true, || {});
        host.post(1., "a", press);
        host.post(2., "field", |t| Input::Text.event(t));
        if signs_out {
            // Another window signs out.
            app.broadcast_fence(99, "/".into());
        }
        let heard = if signs_out { "" } else { "AI" };
        assert_eq!(host.finish(3.), heard);
    }
}

#[test]
fn a_waiting_end_of_a_refused_image_frame_still_arrives() {
    let source = r#"component App
  state trace = "!"
  state turns = 0
  action next
    turns = turns + 1
  action hovered(inside: bool)
    trace = trace + `${inside} `
  view
    column
      image "symbol:star"
      text `${turns}`
      button "Next" press=next testId="next"
      button "Over" hover=hovered press=next testId="over"
"#;
    for (posted_first, enters) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut host = Clocked::new(source, false);
        host.engine().install_hover_receiver();
        let over = host.target("over");
        host.post(1., "over", native(NativeEvent::HoverEnter));
        host.post(1., "next", press);
        assert_eq!(host.finish(1.), "!true ");
        let revision = unsafe { *Box::from_raw(host.session.take(false).cast::<Revision>()) };
        let h = revision.header;
        let lost = Target::new(h.revision, over.node, over.generation);
        let kind = match enters {
            true => NativeEvent::HoverEnter,
            false => NativeEvent::HoverLeave,
        };
        let shown = host.shown;
        let mut queued = false;
        let mut post = |session: &mut ImageSession| {
            session.post_judged(shown, lost, native(kind)(lost), false, &mut queued)
        };
        if posted_first {
            assert!(post(&mut host.session));
        }
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        let engine = &mut host.session.base.engine().unwrap().engine;
        assert_eq!(host.session.images.refuse(engine, ack), Verdict::Accepted);
        if !posted_first {
            assert!(post(&mut host.session));
        }
        let heard = if enters { "!true " } else { "!true false " };
        assert_eq!(
            host.finish(2.),
            heard,
            "first={posted_first} enters={enters}"
        );
    }
}

/// Every image frame after the first carries a frame of the core. A picture's size does too, so an
/// input that names such a frame finds the core frame behind it.
#[test]
fn a_frame_that_only_a_picture_size_made_takes_inputs() {
    let source = r#"component App
  state trace = ""
  action mark(name: string)
    trace = trace + name
  action typed(value: string)
    trace = trace + "I"
  view
    column
      image "https://example.com/a.png" testId="picture"
      button "A" press=mark("A") testId="a"
      input input=typed aria-label="Field" blur=mark("L") testId="field"
"#;
    let mut host = Clocked::new(source, false);
    let picture = host.target("picture");
    let url = "https://example.com/a.png";
    let session = host.session.images.producer.snapshot().header.session;
    let size = scene::NaturalImageSize {
        session,
        revision: picture.revision,
        node: picture.node,
        generation: picture.generation,
        width: 16.,
        height: 48.,
        source_offset: 0,
        source_count: url.len() as u32,
    };
    assert!(unsafe { sizes(&mut host.session, &size, 1, url.as_ptr(), url.len()) });
    let frame = host.session.publish().header;
    assert!(frame.revision > picture.revision);
    host.post(1., "a", press);
    host.post(2., "field", |t| Input::Text.event(t));
    host.post(3., "field", native(NativeEvent::Blur));
    assert_eq!(host.finish(4.), "AIL");
}
