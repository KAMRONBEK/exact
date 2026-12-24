use super::*;

extern "C" {
    fn exact_clock_shown_back(raw: *mut c_void) -> bool;
    fn exact_images_clock_shown_run_shown(raw: *mut c_void, ran: *mut bool) -> bool;
}

const ROUTED_IMAGE: &str = r#"routes nav
  tab home "/"
    next "/next"
    card "/card"

component App
  state label = 0
  state chosen = false
  action choose
    chosen = !chosen
  action follow(url: string)
    nav = push(nav, url)
  action edit(value: string)
    label = label + 10
  action relabel
    label = label + 1
  view
    main navigationKey=`${top(nav).id}` navigate=follow
      for visit in stack(nav) key=visit.id
        column navigationKey=`${visit.id}` navigationBar="none"
          image "symbol:star" width=16 height=16
          if visit.name == "home"
            input input=edit testId="field" aria-label="Field"
            button "Refresh" press=relabel testId="refresh"
            text `${label}`
            link href="/next" testId="open"
              text "Open detail"
          elif visit.name == "next"
            button "Card" press=follow("/card") testId="card"
            text `${label}` testId="label"
            button "Relabel" press=relabel testId="relabel"
          else
            button "Choose" role="tab" aria-selected=chosen press=choose testId="choose"
"#;

struct Host {
    raw: *mut c_void,
    shown: snapshot::Held,
}

impl Host {
    fn new() -> Self {
        let plan = contract::compile(ROUTED_IMAGE).unwrap().encode();
        let v = DEFAULT_VIEWPORT;
        let raw = unsafe {
            exact_images_create(
                plan.as_ptr(),
                plan.len(),
                7,
                v.width,
                v.height,
                v.font,
                Some(measure),
                exact_apple_session::links::Registry::core().into_raw(),
            )
        };
        assert!(!raw.is_null());
        Self {
            raw,
            shown: snapshot::Held::default(),
        }
    }

    fn session(&mut self) -> &mut ImageSession {
        unsafe { &mut *self.raw.cast() }
    }

    fn publish(&mut self, visits: usize) -> ShownIdentity {
        let revision = unsafe { exact_images_take(self.raw) };
        assert!(!revision.is_null(), "expected a new image revision");
        let revision = unsafe { Box::from_raw(revision.cast::<Revision>()) };
        assert!(unsafe {
            snapshot::exact_snapshot_apply(
                (&mut self.shown as *mut snapshot::Held).cast(),
                (&*revision as *const Revision).cast(),
            )
        });
        let identity = unsafe { exact_images_shown_identity(self.raw) };
        assert!(!identity.is_null());
        let h = self.shown.scene.header;
        assert!(unsafe {
            exact_images_acknowledge(
                self.raw,
                &Acknowledgement::new(h.session, h.revision, h.generation),
            )
        });
        assert_eq!(self.shown.scene.entries().len(), visits);
        unsafe { *Box::from_raw(identity) }
    }

    fn target(&mut self, test_id: &str) -> Target {
        let engine = self.session().base.engine().unwrap();
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: test_id.into(),
            })
            .unwrap()
        else {
            panic!("missing {test_id}");
        };
        let shown = &self.shown.scene;
        let item = shown.item(node).unwrap();
        Target::new(shown.header.revision, node, item.node.generation)
    }

    fn run(&mut self, shown: bool, record: Event, expected_url: &str) {
        let before = self
            .session()
            .base
            .engine()
            .unwrap()
            .engine
            .next_turn_index();
        if shown {
            let mut ran = false;
            assert!(unsafe { exact_images_clock_shown_run_shown(self.raw, &mut ran) });
            assert!(ran);
        } else {
            assert!(unsafe { exact_images_run(self.raw) });
        }
        let engine = self.session().base.engine().unwrap();
        assert_eq!(
            engine.engine.next_turn_index(),
            before + 1,
            "expected one turn for {record:?}"
        );
        let turn = engine.engine.latest_turn().unwrap();
        assert_eq!(turn.cause, Cause::Event(record));
        let url = engine.url();
        assert_eq!(
            (turn.verdict, url.as_str()),
            (Verdict::Accepted, expected_url)
        );
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { exact_images_free(self.raw) }
    }
}

unsafe extern "C" fn measure(_: *const u8, _: usize, size: f32, _: f32, out: *mut Metrics) {
    *out = Metrics::new(size, size, size);
}

fn queue_link(host: &mut Host, shown: ShownIdentity) -> Event {
    let target = host.target("open");
    let (_, href) = host.shown.scene.row::<scene::Href>(target.node).unwrap();
    let destination = href.to_owned();
    assert_eq!(destination, "/next");
    let mut queued = false;
    assert!(
        unsafe {
            exact_images_native(
                host.raw,
                &target,
                &shown,
                NativeEvent::Navigate as u32,
                0,
                destination.as_ptr(),
                destination.len(),
                &mut queued,
            )
        } && queued
    );
    Event::Native {
        target,
        kind: NativeEvent::Navigate,
        request: 0,
        value: destination,
    }
}

#[test]
fn a_push_covers_queued_presses_and_edits_on_the_previous_image_route() {
    for (push, present) in [(false, true), (true, true), (true, false)] {
        let mut host = Host::new();
        let shown = host.publish(1);
        let refresh = host.target("refresh");
        let field = host.target("field");
        let press = |raw| {
            let mut queued = false;
            assert!(unsafe { exact_images_press(raw, &refresh, &shown, &mut queued) } && queued);
        };
        let first = if push {
            queue_link(&mut host, shown)
        } else {
            press(host.raw);
            Event::Press { node: refresh.node }
        };
        press(host.raw);
        assert!(Input::Text.post(host.raw, field, shown));
        host.run(true, first, if push { "/next" } else { "/" });
        if present {
            host.publish(if push { 2 } else { 1 });
        }
        for event in ["press", "edit"] {
            let mut ran = false;
            assert!(unsafe { exact_images_clock_shown_run_shown(host.raw, &mut ran) });
            assert_eq!(ran, !push, "{event} after push={push}, presented={present}");
        }
        let session = host.session();
        assert!(session.pending.is_empty());
        let engine = &session.base.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["label".into()]).unwrap(),
            [if push { "0" } else { "12" }]
        );
    }
}

fn open_detail(host: &mut Host) -> ShownIdentity {
    let shown = host.publish(1);
    let link = queue_link(host, shown);
    host.run(true, link, "/next");
    host.publish(2)
}

fn link_and_pop(relabel: bool) {
    let mut host = Host::new();
    let shown = open_detail(&mut host);
    if relabel {
        let target = host.target("relabel");
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &target, &shown, &mut queued) } && queued);
        host.run(true, Event::Press { node: target.node }, "/next");
        host.publish(2);
        assert_eq!(host.shown.scene.header.revision, target.revision + 1);
        let label = host.target("label");
        assert_eq!(
            host.shown.scene.row::<scene::Text>(label.node).unwrap().1,
            "1"
        );
    }
    assert!(unsafe { exact_clock_shown_back(host.raw) });
    host.run(false, Event::Back, "/");
    host.publish(1);
}

#[test]
fn a_routed_image_link_and_completed_platform_pop_reach_the_engine() {
    link_and_pop(false);
}

#[test]
fn a_routed_image_link_and_completed_platform_pop_survive_a_label_revision() {
    link_and_pop(true);
}

#[test]
fn back_history_uses_the_core_revision_behind_the_displayed_image_frame() {
    let mut host = Host::new();
    let shown = open_detail(&mut host);
    let press = |host: &mut Host, name: &str, shown| {
        let target = host.target(name);
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &target, &shown, &mut queued) } && queued);
        host.run(true, Event::Press { node: target.node }, "/card");
    };
    press(&mut host, "card", shown);
    let shown = host.publish(3);
    press(&mut host, "choose", shown);
    let h = host.shown.scene.header;
    let shown = Acknowledgement::new(h.session, h.revision, h.generation);
    let rows = host.shown.scene.entries();
    let source = rows[2].0.visit;
    let destination = rows[0].0.visit;
    let outlet = rows[0].0.outlet;
    // An unpublished edit can invalidate a queued traversal.
    assert!(unsafe { exact_images_traverse(host.raw, shown, outlet, source, destination) });
    assert!(unsafe { exact_images_run(host.raw) });
    let engine = host.session().base.engine().unwrap();
    assert_eq!(
        engine.engine.latest_turn().unwrap().verdict,
        Verdict::Dropped
    );
    assert_eq!(engine.url(), "/card");

    // Role state advances core without changing the basic image frame.
    assert!(unsafe { exact_images_take(host.raw) }.is_null());
    let inner = host.session().images.inner_revision(h.revision).unwrap();
    assert_ne!(inner, shown.revision);
    assert!(unsafe { exact_images_traverse(host.raw, shown, outlet, source, destination) });
    host.run(
        false,
        Event::Traverse {
            shown: Acknowledgement {
                revision: inner,
                ..shown
            },
            outlet,
            source,
            destination,
        },
        "/",
    );
    host.publish(1);
}
