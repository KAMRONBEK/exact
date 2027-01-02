use super::*;
use std::path::Path;

const SCROLL_ENTRY: unsafe extern "C" fn(*mut c_void, u64, *const Target, f64, f64, bool) -> bool =
    scroll;
const SESSION: u64 = 28;

struct Measure;

impl Platform for Measure {
    fn measure(&self, text: &str, size: f32, width: f32) -> Metrics {
        Metrics {
            width: (text.len() as f32 * size).min(width),
            height: size,
            baseline: size,
        }
    }
}

struct Host(*mut c_void);

fn engine() -> Result<CoreEngine, String> {
    engine_for(&fixture(true))
}

fn engine_for(plan: &[u8]) -> Result<CoreEngine, String> {
    exact_apple_session::core_engine(
        plan,
        SESSION,
        Box::new(Measure),
        Viewport {
            width: 390.,
            height: 844.,
            font: 17.,
        },
    )
}

fn assert_press_discarded(host: &mut Host, target: Target, shown: ShownIdentity) {
    let before = host.turns().len();
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.0, &target, &shown, &mut queued) });
    if queued {
        assert!(unsafe { exact_images_run(host.0) });
    }
    assert_eq!(host.turns().len(), before, "the old press ran a turn");
    assert!(
        unsafe { exact_images_take(host.0) }.is_null(),
        "the old press published"
    );
}

#[test]
fn the_owner_reopens_the_core_and_companion_together() {
    let mut first = Host::new();
    let old_target = first.target("replace");
    let old_identity = first.session().shown.unwrap();
    drop(first);

    let owner = ImageSession::build::<true>(SESSION, engine).unwrap();
    let mut next = Host(owner.into_raw());
    next.publish();
    let target = next.target("replace");
    assert_eq!(
        (target.revision, target.node, target.generation),
        (old_target.revision, old_target.node, old_target.generation)
    );
    assert_ne!(next.session().shown.unwrap(), old_identity);
    assert_press_discarded(&mut next, old_target, old_identity);
    assert!(next.press(target));
    assert!(unsafe { exact_images_run(next.0) });
    next.publish();
}

#[test]
#[ignore = "awaits an identity for the image companion construction"]
fn rebuilding_only_the_companion_discards_the_old_press() {
    let mut host = Host::new();
    let target = host.target("replace");
    let shown = host.session().shown.unwrap();
    host.session().images = ImageScene::new(SESSION).unwrap();
    host.publish();
    assert_press_discarded(&mut host, target, shown);
}

#[test]
#[ignore = "awaits an identity for the image companion construction"]
fn reopening_only_the_core_discards_an_old_target_with_fresh_identity() {
    let mut host = Host::new();
    let target = host.target("replace");
    let old_identity = host.session().shown.unwrap();
    host.session().base = Session::prepared::<true>(engine().unwrap()).unwrap();
    let shown = unsafe { exact_images_shown_identity(host.0) };
    assert!(!shown.is_null());
    let fresh = unsafe { *Box::from_raw(shown) };
    assert_ne!(old_identity, fresh);
    assert_press_discarded(&mut host, target, fresh);
}

unsafe fn scroll_checked<const SEED: u8>(
    raw: *mut c_void,
    session: u64,
    t: *const Target,
    offset: f64,
) -> bool {
    scroll_input::<SEED>(
        &mut *raw.cast::<ImageSession>(),
        session,
        t,
        offset,
        10_000.,
        false,
    )
}

impl Host {
    fn new() -> Self {
        Self::open(&fixture(true))
    }

    fn open(plan: &[u8]) -> Self {
        let mut host = Self(
            ImageSession::build::<true>(SESSION, || engine_for(plan))
                .unwrap()
                .into_raw(),
        );
        host.session().base.keep_turns();
        host.publish();
        host
    }

    fn session(&mut self) -> &mut ImageSession {
        unsafe { &mut *self.0.cast::<ImageSession>() }
    }

    fn take(&mut self) -> Acknowledgement {
        let raw = unsafe { exact_images_take(self.0) };
        assert!(!raw.is_null(), "expected a new publication");
        let revision = unsafe { Box::from_raw(raw.cast::<Revision>()) };
        let shown = unsafe { exact_images_shown_identity(self.0) };
        assert!(!shown.is_null());
        unsafe { captured::exact_shown_identity_release(shown) };
        let h = revision.header;
        Acknowledgement::new(h.session, h.revision, h.generation)
    }

    fn acknowledge(&mut self, ack: Acknowledgement) {
        assert!(unsafe { exact_images_acknowledge(self.0, &ack) });
    }

    fn publish(&mut self) {
        let ack = self.take();
        self.acknowledge(ack);
    }

    fn target(&mut self, name: &str) -> Target {
        let s = self.session();
        let answer = s
            .base
            .engine()
            .unwrap()
            .sync(Question::Find {
                test_id: name.into(),
            })
            .unwrap();
        let Answered::Node(Some(id)) = answer else {
            panic!("missing {name}")
        };
        let shown = s.images.producer.snapshot();
        Target::new(
            shown.header.revision,
            id,
            shown.item(id).unwrap().node.generation,
        )
    }

    fn press(&mut self, target: Target) -> bool {
        let shown = self.session().shown.unwrap();
        let mut queued = false;
        unsafe { exact_images_press(self.0, &target, &shown, &mut queued) && queued }
    }

    fn report(&self, target: Target) -> bool {
        unsafe { SCROLL_ENTRY(self.0, 28, &target, 10_000., 10_000., false) }
    }

    fn seeded_report<const SEED: u8>(&self, target: Target) -> bool {
        if SEED == 0 {
            self.report(target)
        } else {
            unsafe { scroll_checked::<SEED>(self.0, 28, &target, 10_000.) }
        }
    }

    fn turns(&mut self) -> Vec<Turn> {
        self.session().base.engine().unwrap().turns(0)
    }

    fn edges(&mut self, probe: Target) -> Vec<String> {
        let result = self
            .session()
            .base
            .engine()
            .unwrap()
            .sync(Question::Text { node: probe.node });
        let Ok(Answered::Texts(text)) = result else {
            panic!("missing edges: {result:?}")
        };
        text
    }
}

#[test]
fn the_image_snapshot_exports_the_shelf_margin() {
    unsafe extern "C" {
        fn exact_images_snapshot_zoom_settings(
            raw: *const c_void,
            node: u32,
        ) -> *const scene::ScrollZoom;
        fn exact_images_snapshot_scroll_zoom(raw: *const c_void, node: u32) -> f32;
        fn exact_images_revision_scroll_zooms(
            raw: *const c_void,
            count: *mut usize,
        ) -> *const scene::ScrollZoom;
        fn exact_images_snapshot_scroll_clip(
            raw: *const c_void,
            node: u32,
        ) -> *const scene::ScrollClip;
    }
    let plan = contract::compile(
        r#"component App:
  view:
    scroll height=120 overflow-x="scroll" overflow-y="hidden" -exact-scroll-clip-margin=8 -exact-max-zoom=4 -exact-initial-zoom=2 -exact-zoom-center-x=0.25 -exact-zoom-center-y=0.75:
      image "symbol:star" alt="" width=500 height=120
"#,
    )
    .unwrap();
    let mut engine = engine_for(&plan.encode()).unwrap();
    engine.open("/").unwrap();
    let mut images = ImageScene::new(SESSION).unwrap();
    let revision = images.take(&mut engine).unwrap().unwrap();
    let mut held = snapshot::Held::default();
    held.scene.apply(&revision).unwrap();
    let node = held.scene.tables().roots[0];
    let raw = std::ptr::from_ref(&held).cast();
    unsafe {
        let mut count = 0;
        let rows =
            exact_images_revision_scroll_zooms(std::ptr::from_ref(&revision).cast(), &mut count);
        assert_eq!(count, 1);
        assert_eq!(((*rows).node, (*rows).max), (node, 4.));
        let settings = exact_images_snapshot_zoom_settings(raw, node)
            .as_ref()
            .unwrap();
        assert_eq!(
            (settings.initial, settings.center_x, settings.center_y),
            (2., 0.25, 0.75)
        );
        assert!(exact_images_snapshot_zoom_settings(raw, u32::MAX).is_null());
        assert_eq!(exact_images_snapshot_scroll_zoom(raw, node), 4.);
        assert_eq!(exact_images_snapshot_scroll_zoom(raw, u32::MAX), 0.);
        let row = exact_images_snapshot_scroll_clip(raw, node)
            .as_ref()
            .unwrap();
        assert_eq!((row.node, row.x, row.y), (node, 0., 8.));
        assert!(exact_images_snapshot_scroll_clip(raw, u32::MAX).is_null());
    }
}

#[test]
fn safe_area_changes_reuse_the_core_projection_for_images() {
    for rows in [8, 512] {
        let source = format!(
            r#"component App:
  view:
    column width="100%" height="100%" box-sizing="border-box" padding-top="env(safe-area-inset-top)":
      scroll height=100 testId="port" flex-shrink=0:
        image "symbol:star" width=16 height=16
        for i in range({rows}) key=i:
          text `Row ${{i}}` height=44 flex-shrink=0
"#
        );
        let plan = contract::compile(&source).unwrap().encode();
        let mut control = engine_for(&plan).unwrap();
        let mut engine = engine_for(&plan).unwrap();
        control.open("/").unwrap();
        engine.open("/").unwrap();
        let mut images = ImageScene::new(SESSION).unwrap();
        let sites = |engine: &CoreEngine| engine.table_work().unwrap().sites_projected;
        let mut previous = Vec::new();
        for top in [0., 62., 24., 0.] {
            let mut sample = engine.viewport_sample();
            sample.safe_area.top = top;
            let before = (sites(&control), sites(&engine));
            let changed = engine.resize_with_sample(sample);
            assert_eq!(control.resize_with_sample(sample), changed);
            if changed == Verdict::Accepted {
                assert!(engine.project_companion_snapshot().unwrap().is_none());
            }
            let core = control.take_image_revision().unwrap().unwrap().header;
            let image = images
                .take_with_access(&mut engine, true)
                .unwrap()
                .unwrap()
                .header;
            let work = (sites(&control) - before.0, sites(&engine) - before.1);
            assert_eq!(work.1, work.0, "{rows} rows at inset {top}");
            if cfg!(debug_assertions) && changed == Verdict::Accepted && before.0 != 0 {
                assert!(work.0 <= 2, "{rows} rows at inset {top}");
            }
            eprintln!(
                "{rows} rows, top {top}: {} core sites, {} with images",
                work.0, work.1
            );
            let held = images.producer.snapshot().tables();
            let port = held
                .items
                .iter()
                .find(|i| i.node.flags & scene::flag::SCROLLS != 0)
                .unwrap();
            assert_eq!((port.node.y, port.node.height), (top, 100.));
            assert_eq!(held.sides.images.len(), 1);
            let prior = sites(&engine);
            assert_eq!(held, images.project_live(&engine).unwrap().unwrap());
            if cfg!(debug_assertions) {
                assert!(sites(&engine) >= prior + rows as u64);
            }
            assert_eq!(
                control.acknowledge(Acknowledgement::new(
                    core.session,
                    core.revision,
                    core.generation
                )),
                Verdict::Accepted
            );
            assert_eq!(
                images.acknowledge(
                    &mut engine,
                    Acknowledgement::new(image.session, image.revision, image.generation)
                ),
                Verdict::Accepted
            );
            let text = images.retained_text();
            assert_eq!(text.len(), rows);
            if !previous.is_empty() {
                let copied = text.iter().zip(previous).filter(|(a, b)| **a != *b).count();
                assert_eq!(copied, 0, "{rows} rows at inset {top}");
            }
            previous = text;
            let prior = sites(&engine);
            assert_eq!(engine.resize_with_sample(sample), Verdict::Idle);
            assert!(images.take(&mut engine).unwrap().is_none());
            assert_eq!(sites(&engine), prior);
        }
    }
}

#[test]
fn image_scroll_reuses_the_presented_rows_for_offset_only_reports() {
    for rows in [8, 512] {
        let source = format!(
            r#"component App:
  view:
    column width="100%":
      image "symbol:star" width=16 height=16
      scroll height=100 testId="port":
        for i in range({rows}) key=i:
          text `Row ${{i}}` height=44 flex-shrink=0
"#
        );
        let mut host = Host::open(&contract::compile(&source).unwrap().encode());
        let port = host.target("port");
        let projected = |host: &mut Host| {
            host.session()
                .base
                .engine()
                .unwrap()
                .engine
                .table_work()
                .unwrap()
                .sites_projected
        };
        let start = host.turns().len();
        let maximum = 44. * f64::from(rows) - 100.;
        let before = projected(&mut host);
        for offset in 1..=8 {
            assert!(unsafe {
                SCROLL_ENTRY(host.0, SESSION, &port, f64::from(offset), maximum, false)
            });
        }
        let added = projected(&mut host) - before;
        let turns = host.turns();
        assert_eq!(turns.len(), start + 8);
        assert!(turns[start..]
            .iter()
            .all(|turn| turn.verdict == Verdict::Accepted));
        assert_eq!(added, 0, "{rows} rows, eight offsets");
        // Demonstrate that an unnecessary projection would trip the work check.
        if cfg!(debug_assertions) {
            let engine = &host.session().base.engine().unwrap().engine;
            engine.project_tables().unwrap().unwrap();
            assert!(projected(&mut host) >= before + rows as u64);
        }
    }
}

#[test]
fn scroll_completion_follows_the_acknowledged_frame_until_replacement() {
    let src = r#"component App:
  state count = 0
  action settled:
    count = count + 1
  view:
    column width="100%":
      image "symbol:star" width=16 height=16
      text `Count: ${count}` aria-label=`Position ${count}` testId="count"
      text "Other" aria-label="Stable" testId="other"
      scroll height=100 testId="list" scrollend=settled:
        view height=600 flex-shrink=0
"#;
    let mut host = Host::open(&contract::compile(src).unwrap().encode());
    let list = host.target("list");
    let count = host.target("count");
    let finish = |host: &Host, offset| {
        assert!(unsafe { SCROLL_ENTRY(host.0, SESSION, &list, offset, 500., true) });
    };
    finish(&host, 65.);
    assert_eq!(host.edges(count), ["Count: 1"]);
    let ack = host.take();
    assert_ne!(list.revision, ack.revision);
    finish(&host, 95.);
    assert_eq!(host.edges(count), ["Count: 2"]);
    assert_eq!(host.turns().last().unwrap().verdict, Verdict::Accepted);
    host.acknowledge(ack);
    let other = u64::from(host.target("other").node);
    let buffers = |images: &ImageScene| {
        let held = images.retained_sides();
        let text = &held.texts[&other].1;
        let label = &held.labels[&other].1;
        assert_eq!(text, "Other");
        assert_eq!(label, "Stable");
        (text.as_ptr(), label.as_ptr())
    };
    let before = buffers(&host.session().images);
    finish(&host, 120.);
    assert!(dropped(host.turns().last().unwrap(), list));
    let next = host.take();
    finish(&host, 150.);
    assert!(dropped(host.turns().last().unwrap(), list));
    host.acknowledge(next);
    assert_eq!(host.edges(count), ["Count: 2"]);
    let images = &host.session().images;
    let shown = images.producer.snapshot();
    assert_eq!(shown.row::<scene::Text>(count.node).unwrap().1, "Count: 2");
    assert_eq!(
        shown.row::<scene::Label>(count.node).unwrap().1,
        "Position 2"
    );
    assert_eq!(buffers(images), before);
}

#[test]
fn moving_insets_recheck_accessibility_when_the_host_changes_mode() {
    let source = r#"component App:
  view:
    column:
      image "symbol:star" width=16 height=16
      column height=150 box-sizing="border-box" padding-top="env(safe-area-inset-top)":
        button "Selected" role="checkbox" aria-checked=true
"#;
    let mut engine = engine_for(&contract::compile(source).unwrap().encode()).unwrap();
    engine.open("/").unwrap();
    let mut images = ImageScene::new(SESSION).unwrap();
    for (top, accessible) in [(0., false), (62., true), (24., false)] {
        let mut sample = engine.viewport_sample();
        sample.safe_area.top = top;
        engine.resize_with_sample(sample);
        let h = images
            .take_with_access(&mut engine, accessible)
            .unwrap()
            .unwrap()
            .header;
        let shown = images.producer.snapshot().tables();
        assert_eq!(
            shown.sides.roles.values().any(|(role, _)| role.state != 0),
            accessible
        );
        assert_eq!(
            images.acknowledge(
                &mut engine,
                Acknowledgement::new(h.session, h.revision, h.generation)
            ),
            Verdict::Accepted
        );
    }
}

#[test]
fn a_tint_edit_alone_or_with_a_moving_inset_reaches_one_image_frame() {
    let src = r#"component App:
  state red = false
  action toggle:
    red = !red
  view:
    column:
      image "assets/photo.png" testId="photo" width=16 height=16 -exact-tint-color=(red ? "red" : "blue")
      column height=150 box-sizing="border-box" padding-top="env(safe-area-inset-top)":
        button "Swap" press=toggle testId="swap"
"#;
    let mut host = Host::open(&contract::compile(src).unwrap().encode());
    let photo = host.target("photo").node;
    for (top, expected) in [
        (0., 0xff0000ff),
        (0., 0x0000ffff),
        (62., 0xff0000ff),
        (24., 0x0000ffff),
    ] {
        let swap = host.target("swap");
        assert!(host.press(swap) && unsafe { exact_images_run(host.0) });
        if top != 0. {
            let engine = &mut host.session().base.engine().unwrap().engine;
            let mut sample = engine.viewport_sample();
            sample.safe_area.top = top;
            assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
        }
        host.publish();
        let shown = host.session().images.producer.snapshot();
        assert_eq!(shown.item(swap.node).unwrap().node.y, top);
        let (style, _) = shown.row::<scene::ImageStyle>(photo).unwrap();
        assert_eq!((style.light, style.dark), (expected, expected));
        assert!(unsafe { exact_images_take(host.0) }.is_null());
    }
}

fn fixture(image: bool) -> Vec<u8> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../images/tests/scroll/app.contract");
    let source = std::fs::read_to_string(fixture).unwrap();
    let image_row = "            image \"symbol:star\" alt=\"\" width=16 height=16\n";
    assert_eq!(source.matches(image_row).count(), 1);
    let source = if image {
        source
    } else {
        source.replacen(image_row, "", 1)
    };
    contract::compile(&source).unwrap().encode()
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { exact_images_free(self.0) }
    }
}

fn replaced_rows<const SEED: u8>(publish_first: bool) -> Result<(), &'static str> {
    let mut host = Host::new();
    let first = host.target("first");
    let edges = host.target("edges");
    let replace = host.target("replace");
    assert!(host.press(replace));
    if publish_first {
        assert!(unsafe { exact_images_run(host.0) });
        host.publish();
    }
    let at = host.turns().len();
    assert!(unsafe { scroll_checked::<SEED>(host.0, 28, &first, 115.) });
    let turns = host.turns();
    let current = if publish_first {
        host.target("first")
    } else {
        let engine = &host.session().base.engine().unwrap().engine;
        assert_eq!(engine.node_generation(first.node), Some(first.generation));
        first
    };
    assert_eq!(
        (current.node, current.generation),
        (first.node, first.generation)
    );
    if publish_first {
        assert!(current.revision > first.revision);
    } else {
        assert!(
            matches!(turns[at].cause, Cause::Event(Event::Press { node }) if node == replace.node)
        );
    }
    let report = turns.last().unwrap();
    let visible = host.edges(edges);
    if SEED == ALLOW_OLD_SCROLL {
        assert_eq!(visible, ["First: 1 Second: 0"]);
        assert_eq!(report.verdict, Verdict::Accepted);
        assert!(report.writes.iter().any(|write| write.slot == "firstEdges"));
    }
    if !dropped(report, first) || visible != ["First: 0 Second: 0"] {
        return Err("an old middle offset reached the replacement rows");
    }
    Ok(())
}

#[test]
fn older_scroll_drops_when_the_same_list_replaces_its_rows() {
    for publish_first in [true, false] {
        replaced_rows::<0>(publish_first).unwrap();
        let cause = replaced_rows::<ALLOW_OLD_SCROLL>(publish_first).unwrap_err();
        assert_eq!(cause, "an old middle offset reached the replacement rows");
        eprintln!("older-offset seed refused (publish first: {publish_first}): {cause}");
    }
}

#[test]
fn core_also_drops_the_middle_offset_after_rows_are_replaced() {
    #[cfg(not(target_os = "ios"))]
    use exact_apple_inputs::entries::exact_session_scrolled;
    use exact_apple_session::{exact_session_press, exact_session_run, Session as PlainSession};
    let mut base =
        PlainSession::boot::<true>(&fixture(false), 28, 390., 844., 17., Box::new(Measure))
            .unwrap();
    let raw = (&mut base as *mut PlainSession).cast();
    let mut shown = exact_core_scene::Snapshot::default();
    let mut publish = |s: &mut PlainSession| {
        let r = s.take().unwrap();
        shown.apply(&r).unwrap();
        let h = r.header;
        assert_eq!(
            s.engine().unwrap().acknowledge(Acknowledgement::new(
                h.session,
                h.revision,
                h.generation
            )),
            Verdict::Accepted
        );
        shown.clone()
    };
    let snapshot = publish(&mut base);
    let target = |s: &mut PlainSession, name: &str| {
        let Answered::Node(Some(node)) = s
            .engine()
            .unwrap()
            .sync(Question::Find {
                test_id: name.into(),
            })
            .unwrap()
        else {
            panic!("missing {name}");
        };
        Target::new(
            snapshot.header.revision,
            node,
            snapshot.item(node).unwrap().node.generation,
        )
    };
    let first = target(&mut base, "first");
    let replace = target(&mut base, "replace");
    let edges = target(&mut base, "edges");
    assert!(unsafe { exact_session_press(raw, &replace) && exact_session_run(raw) });
    let current = publish(&mut base);
    assert!(current.header.revision > first.revision);
    assert_eq!(
        current.item(first.node).unwrap().node.generation,
        first.generation
    );
    // The plain reference entry is absent from the iOS image product.
    #[cfg(target_os = "ios")]
    {
        let h = snapshot.header;
        let (record, value) =
            exact_engine_api::scroll_observation(h.session, h.generation, first, 115., 200., false);
        assert!(base.post(Event::Observed { record, value }) && unsafe { exact_session_run(raw) });
    }
    #[cfg(not(target_os = "ios"))]
    assert!(unsafe {
        exact_session_scrolled(
            raw,
            snapshot.header.session,
            snapshot.header.generation,
            &first,
            115.,
            200.,
            false,
        )
    });
    let engine = base.engine().unwrap();
    assert!(dropped(engine.turns(0).last().unwrap(), first));
    assert_eq!(
        engine.sync(Question::Text { node: edges.node }),
        Ok(Answered::Texts(vec!["First: 0 Second: 0".into()]))
    );
}

fn ordered_scroll<const SEED: u8>() -> Result<(), &'static str> {
    let mut host = Host::new();
    let edges = host.target("edges");
    let second = host.target("second");
    let remove = host.target("remove");
    let before = host.turns().len();
    assert!(host.press(remove));
    host.seeded_report::<SEED>(second);
    if host.edges(edges) != ["First: 0 Second: 0"] {
        return Err("the second edge ran before the queued Remove action");
    }
    let turns = host.turns();
    let [press, scroll] = &turns[before..] else {
        return Err("expected a press and a scroll observation");
    };
    if !matches!(press.cause, Cause::Event(Event::Press { node }) if node == remove.node)
        || press.verdict != Verdict::Accepted
        || !dropped(scroll, second)
    {
        return Err("the report was not dropped after the queued Remove action");
    }
    Ok(())
}

fn dropped(turn: &Turn, target: Target) -> bool {
    matches!(&turn.cause, Cause::Event(Event::Observed { record, .. })
        if (record.node, record.node_generation, record.revision) == (target.node, target.generation, target.revision))
        && turn.verdict == Verdict::Dropped
        && turn.writes.is_empty()
}

#[test]
fn scroll_resolves_after_an_earlier_queued_press() {
    ordered_scroll::<0>().unwrap();
    let cause = ordered_scroll::<SKIP_EARLIER_INPUT>().unwrap_err();
    assert_eq!(cause, "the second edge ran before the queued Remove action");
    eprintln!("queued-input seed refused: {cause}");
}

/// How a broken companion hands its waiting press to the engine.
#[derive(Clone, Copy, PartialEq)]
enum Handover {
    InOrder,
    /// It posts the press again behind the later inputs.
    Reposted,
    /// It runs the press and leaves a copy in the queue.
    Copied,
}

fn queued_input(earlier: usize, later: usize, handover: Handover) -> Result<(), &'static str> {
    let mut host = Host::new();
    let removed = host.target("second");
    let press = host.target("remove");
    let other = host.target("replace");
    let edges = host.target("edges");
    let before = host.turns().len();
    let post = |host: &mut Host| {
        assert_eq!(
            host.session()
                .base
                .engine()
                .unwrap()
                .post(Event::Press { node: other.node }),
            Verdict::Queued
        );
    };
    for _ in 0..earlier {
        post(&mut host);
    }
    assert!(host.press(press));
    for _ in 0..later {
        post(&mut host);
    }
    assert_eq!(unsafe { pending_inputs(host.0) }, earlier + 1 + later);
    if handover != Handover::InOrder {
        let session = host.session();
        let event = session.pending[earlier].input().event().clone();
        if handover == Handover::Reposted {
            session.pending.remove(earlier);
        }
        if session.base.engine().unwrap().post(event) != Verdict::Queued {
            return Err("a full engine queue refused the earlier companion press");
        }
    }
    assert!(host.report(removed));
    let turns = host.turns();
    if turns[before..turns.len() - 1]
        .iter()
        .map(|turn| match turn {
            Turn {
                cause: Cause::Event(Event::Press { node }),
                verdict: Verdict::Accepted,
                ..
            } => Some(*node),
            _ => None,
        })
        .ne(std::iter::repeat_n(Some(other.node), earlier)
            .chain(std::iter::once(Some(press.node)))
            .chain(std::iter::repeat_n(Some(other.node), later)))
    {
        return Err("later engine inputs overtook the companion press or were lost");
    }
    assert!(dropped(turns.last().unwrap(), removed));
    assert_eq!(host.edges(edges), ["First: 0 Second: 0"]);
    assert!(host.session().pending.is_empty());
    assert_eq!(unsafe { pending_inputs(host.0) }, 0);
    Ok(())
}

#[test]
fn companion_press_precedes_later_engine_inputs_even_at_capacity() {
    const OVERTOOK: &str = "later engine inputs overtook the companion press or were lost";
    const REFUSED: &str = "a full engine queue refused the earlier companion press";
    for (later, seeded_failure) in [(2, OVERTOOK), (16, REFUSED)] {
        let start = std::time::Instant::now();
        queued_input(0, later, Handover::InOrder).unwrap();
        queued_input(1, later, Handover::InOrder).unwrap();
        eprintln!(
            "queue: {later} later inputs, {} and {} total recorded turns, {:?}",
            later + 2,
            later + 3,
            start.elapsed()
        );
        for handover in [Handover::Reposted, Handover::Copied] {
            assert_eq!(queued_input(0, later, handover), Err(seeded_failure));
        }
    }
}

#[test]
fn companion_edit_refuses_a_full_engine_queue_at_post() {
    check_full_queue(|host, target, text| {
        let shown = host.session().shown.unwrap();
        unsafe {
            exact_images_text(
                host.0,
                &target,
                &shown,
                text.as_ptr(),
                text.len(),
                &mut false,
            )
        }
    })
    .unwrap();
    let seed = check_full_queue(|host, target, text| {
        let session = host.session();
        let shown = session.shown.unwrap();
        let engine = &mut session.base.engine().unwrap().engine;
        while let Some(input) = engine.park_input() {
            session.pending.push_back(Pending::Engine(input));
        }
        let text = std::str::from_utf8(text).unwrap().into();
        let node = target.node;
        assert_eq!(engine.post(Event::Text { node, text }), Verdict::Queued);
        let input = engine.park_input().unwrap();
        session
            .pending
            .push_back(Pending::Shown(shown, target, input));
        true
    });
    assert_eq!(seed, Err("the companion accepted an edit at capacity"));
    eprintln!("queue seed refused: {}", seed.unwrap_err());
}

fn check_full_queue(
    edit: impl FnOnce(&mut Host, Target, &[u8]) -> bool,
) -> Result<(), &'static str> {
    let mut host = Host::new();
    let target = host.target("replace");
    let before = host.turns().len();
    let session = host.session();
    let engine = session.base.engine().unwrap();
    let event = Event::Press { node: target.node };
    while engine.post(event.clone()) == Verdict::Queued {}
    let count = engine.engine.posted_len();
    assert_eq!(count, 16);
    if edit(&mut host, target, b"Refused") {
        return Err("the companion accepted an edit at capacity");
    }
    let session = host.session();
    assert!(session.base.image_error().contains("QueueFull"));
    assert!(session.pending.is_empty());
    assert_eq!(session.base.engine().unwrap().engine.posted_len(), count);
    unsafe { drain_input(host.0) }.expect("the companion drains its full queue");
    assert_eq!(host.turns().len() - before, count);
    Ok(())
}

fn stale_press_with_a_full_queue<const SEED: bool>(
    publish_removal: bool,
    retained: usize,
) -> Result<usize, &'static str> {
    let plan = contract::compile(&format!(
        r#"component App
  state keep = true
  action remove
    keep = false
  view
    column
      image "symbol:star" width=16 height=16
      button "Remove" press=remove testId="remove"
      button "Control" press=remove testId="replace"
      if keep
        button "Retire" press=remove testId="removed-action"
      for row in range({retained}) key=row
        text "retained"
"#
    ))
    .unwrap()
    .encode();
    let mut host = Host::open(&plan);
    let stale = host.target("removed-action");
    let remove = host.target("remove");
    assert!(host.press(remove) && unsafe { exact_images_run(host.0) });
    if publish_removal {
        host.publish();
    }
    let control = host.target("replace");
    let before = host.turns().len();
    let engine = host.session().base.engine().unwrap();
    while engine.post(Event::Press { node: control.node }) == Verdict::Queued {}
    let count = engine.engine.posted_len();
    assert_eq!(count, 16);
    let session = host.session();
    let held = session.images.producer.snapshot();
    let shown_revision = held.header.revision;
    let nodes = held.all_reading_order().len();
    let shown = session.shown.unwrap();
    let mut queued = true;
    let accepted = if SEED {
        host.session().post_shown::<true>(
            shown,
            stale,
            Event::Press { node: stale.node },
            #[cfg(exact_native)]
            false,
            &mut queued,
        )
    } else {
        unsafe { exact_images_press(host.0, &stale, &shown, &mut queued) }
    };
    if !accepted || queued || !host.session().base.image_error().is_empty() {
        return Err("a retired companion target reported QueueFull");
    }
    assert_eq!(host.turns().len(), before);
    let session = host.session();
    assert_eq!(
        session.images.producer.snapshot().header.revision,
        shown_revision
    );
    assert!(session.pending.is_empty());
    assert_eq!(session.base.engine().unwrap().engine.posted_len(), count);
    assert!(!unsafe { exact_images_press(host.0, &control, &shown, &mut queued) });
    assert!(host.session().base.image_error().contains("QueueFull"));
    Ok(nodes)
}

#[test]
fn companion_checks_retired_targets_before_refusing_a_full_queue() {
    // A retired target adds zero queue entries, turns and publications at either scene size.
    for publish in [false, true] {
        let mut measured = [0; 2];
        for (output, retained) in measured.iter_mut().zip([8, 256]) {
            let start = std::time::Instant::now();
            *output = stale_press_with_a_full_queue::<false>(publish, retained).unwrap();
            assert_eq!(
                stale_press_with_a_full_queue::<true>(publish, retained),
                Err("a retired companion target reported QueueFull")
            );
            eprintln!("full queue with removal published={publish}: {output} scene nodes, 16 retained inputs, 0 newly queued, run or published, {:?}", start.elapsed());
        }
        assert!(measured[1] >= measured[0] * 8, "{measured:?}");
    }
}

fn wake_after_press(
    wake: unsafe extern "C" fn(*mut c_void, *const ArmedDeadline, f64, *mut bool) -> bool,
) -> Result<(), &'static str> {
    let mut host = Host::new();
    let arm = host.target("arm");
    let remove = host.target("remove");
    assert!(host.press(arm) && unsafe { exact_images_run(host.0) });
    let deadline = host
        .session()
        .base
        .engine()
        .unwrap()
        .engine
        .armed_deadline()
        .unwrap();
    let before = host.turns().len();
    assert!(host.press(remove));
    assert!(unsafe { wake(host.0, &deadline, deadline.time.at_ms, &mut false) });
    if !matches!(&host.turns()[before..], [press]
        if matches!(press.cause, Cause::Event(Event::Press { node }) if node == remove.node)
            && press.verdict == Verdict::Accepted)
    {
        return Err("the clock overtook the queued companion press");
    }
    let current = host
        .session()
        .base
        .engine()
        .unwrap()
        .engine
        .armed_deadline()
        .unwrap();
    assert_ne!(deadline.owner, current.owner);
    assert_eq!(deadline.time.at_ms, current.time.at_ms);
    let mut ran = false;
    assert!(unsafe { wake(host.0, &current, current.time.at_ms, &mut ran) });
    assert!(ran);
    assert!(matches!(
        host.turns().last().unwrap().cause,
        Cause::ClockFired(_)
    ));
    Ok(())
}

#[test]
fn wake_keeps_its_order_after_companion_input() {
    wake_after_press(exact_images_wake).unwrap();
    let cause = wake_after_press(captured::both::fire).unwrap_err();
    assert_eq!(cause, "the clock overtook the queued companion press");
    eprintln!("direct clock seed refused: {cause}");
}

fn covered_scroll<const SEED: u8>() -> Result<(), &'static str> {
    let mut host = Host::new();
    let first = host.target("first");
    let edges = host.target("edges");
    let s = host.session();
    assert!(s.base.open("/detail"));
    let engine = &s.base.engine().unwrap().engine;
    assert_eq!(engine.node_generation(first.node), Some(first.generation));
    let before = host.turns().len();
    host.seeded_report::<SEED>(first);
    let turns = host.turns();
    if !matches!(&turns[before..], [scroll] if dropped(scroll, first)) {
        return Err("the report targeted a list covered by the detail route");
    }
    assert_eq!(host.edges(edges), ["First: 0 Second: 0"]);
    Ok(())
}

#[test]
fn scroll_drops_a_covered_node_still_in_its_kernel_slot() {
    covered_scroll::<0>().unwrap();
    // CoreEngine also drops scrolls on covered nodes inside its own scroll handler,
    // so verify directly that the companion check rejects the covered target even
    // while its slot remains live.
    let mut host = Host::new();
    let first = host.target("first");
    let s = host.session();
    assert!(s.base.open("/detail"));
    let engine = &s.base.engine().unwrap().engine;
    assert_eq!(engine.node_generation(first.node), Some(first.generation));
    assert!(!s.images.scroll_target::<false>(engine, first).unwrap());
}
#[test]
fn image_scrollend_batch_keeps_surviving_targets_only() {
    for retire in [false, true] {
        let action = if retire { "    keep = false" } else { "" };
        let source = format!(
            r#"component App:
  state keep = true
  state count = 0
  action first:
    count = count + 1
{action}
  action second:
    count = count + 10
  view:
    column width="100%":
      image "symbol:star" width=16 height=16
      text `Count: ${{count}}` testId="count"
      scroll height=100 testId="first" scrollend=first:
        view height=600 flex-shrink=0
      if keep:
        scroll height=100 testId="second" scrollend=second:
          view height=600 flex-shrink=0
"#
        );
        let plan = contract::compile(&source).unwrap().encode();
        let mut host = Host(
            ImageSession::build::<true>(SESSION, || engine_for(&plan))
                .unwrap()
                .into_raw(),
        );
        host.session().base.keep_turns();
        host.publish();
        let first = host.target("first");
        let second = host.target("second");
        let count = host.target("count");
        assert!(unsafe { SCROLL_ENTRY(host.0, SESSION, &first, 65., 10_000., true) });
        assert!(unsafe { SCROLL_ENTRY(host.0, SESSION, &second, 95., 10_000., true) });
        assert_eq!(
            host.edges(count),
            [if retire { "Count: 1" } else { "Count: 11" }]
        );
        assert_eq!(dropped(host.turns().last().unwrap(), second), retire);
    }
}

fn batch<const SEED: u8>() -> Result<(), &'static str> {
    let mut host = Host::new();
    let first = host.target("first");
    let second = host.target("second");
    let edges = host.target("edges");
    assert!(
        first.node < second.node,
        "the flush orders its scrolls by node"
    );
    assert!(host.report(first), "the first scroll fires its edge");
    if !host.seeded_report::<SEED>(second) {
        return Err("the obsolete second scroll caused a host refusal");
    }
    assert!(host.session().base.image_error().is_empty());
    assert_eq!(host.edges(edges), ["First: 1 Second: 0"]);
    assert!(dropped(host.turns().last().unwrap(), second));
    Ok(())
}

#[test]
fn a_second_report_in_the_same_batch_drops_without_refusal() {
    batch::<0>().unwrap();
    let cause = batch::<REFUSE_DROPPED_SCROLL>().unwrap_err();
    assert_eq!(cause, "the obsolete second scroll caused a host refusal");
    eprintln!("stale-refusal seed refused: {cause}");
}

#[test]
fn malformed_scroll_refuses_before_running_earlier_input() {
    let mut host = Host::new();
    let first = host.target("first");
    let remove = host.target("remove");
    assert!(host.press(remove));
    let before = host.turns().len();
    for (offset, maximum) in [(f64::NAN, 10_000.), (20., f64::INFINITY), (20., -1.)] {
        assert!(!unsafe { SCROLL_ENTRY(host.0, 28, &first, offset, maximum, false) });
    }
    assert_eq!(host.turns().len(), before);
    assert_eq!(host.session().pending.len(), 1);
    assert!(host.session().base.image_error().contains("finite offset"));
}

#[test]
fn reading_ahead_accepts_a_current_noninteractive_photo_without_a_turn() {
    let rows = (0..40)
        .map(|i| format!(r#"Item(id={i}, photo="https://cdn.example/{i}")"#))
        .collect::<Vec<_>>()
        .join(", ");
    let source = r#"type Item = { id: number, photo: string }
component App:
  state items: Item[] = [ROWS]
  view:
    list virtualized=true width=320 height=180 estimated-item-height=120 testId="list":
      for row in items key=row.id:
        image row.photo width=300 height=120 testId=`p${row.id}`
"#
    .replace("ROWS", &rows);
    let plan = contract::compile(&source).unwrap().encode();
    let mut host = Host(
        ImageSession::build::<true>(SESSION, || engine_for(&plan))
            .unwrap()
            .into_raw(),
    );
    host.publish();
    let list = host.target("list");
    let photo = host.target("p0");
    extern "C" fn copy(raw: *mut c_void, bytes: *const u8, count: usize) {
        unsafe {
            (*raw.cast::<Vec<String>>())
                .push(String::from_utf8(slice::from_raw_parts(bytes, count).to_vec()).unwrap())
        }
    }
    let read = |list, target: Target| {
        let mut output = Vec::<String>::new();
        unsafe {
            exact_images_ahead(
                host.0,
                list,
                &target,
                true,
                (&mut output as *mut Vec<String>).cast(),
                copy,
            )
        };
        output
    };
    let urls = read(list.node, photo);
    assert_eq!(urls.len(), 4);
    assert!(urls.iter().all(|u| u.starts_with("https://cdn.example/")));
    assert!(read(photo.node, photo).is_empty());
    assert!(read(list.node, list).is_empty());
    assert!(read(
        list.node,
        Target::new(photo.revision, photo.node, photo.generation + 1)
    )
    .is_empty());
    assert!(read(
        list.node,
        Target::new(photo.revision + 1, photo.node, photo.generation)
    )
    .is_empty());
    assert!(unsafe { exact_images_take(host.0) }.is_null());
}

#[cfg(exact_native)]
fn placement_host(source: &str) -> Host {
    let plan = contract::compile(source).unwrap().encode();
    let host = Host(
        ImageSession::build::<true>(SESSION, || engine_for(&plan))
            .unwrap()
            .into_raw(),
    );
    unsafe { captured::both::place_lists(host.0, 0.5) };
    host
}

#[cfg(all(exact_native, target_os = "ios"))]
#[test]
fn an_image_list_opens_at_the_end_and_retires_the_answered_request() {
    let mut host = placement_host(include_str!("placement.contract"));
    host.publish();
    let list = host.target("feed");
    let frame = host.session().images.producer.snapshot();
    let h = frame.header;
    let (row, _) = frame
        .row::<scene::ScrollPlacement>(list.node)
        .expect("missing opening placement");
    assert_eq!(
        (row.node, row.kind, row.sequence, row.input_epoch),
        (list.node, 0, 1, 0)
    );
    assert!(unsafe {
        placed(
            host.0,
            h.session,
            h.generation,
            &list,
            1,
            0,
            0,
            0.,
            600.,
            false,
        )
    });
    host.publish();
    let frame = host.session().images.producer.snapshot();
    assert!(frame.row::<scene::ScrollPlacement>(list.node).is_none());
    assert!(unsafe { exact_images_take(host.0) }.is_null());
}

#[cfg(exact_native)]
fn placement_host_with_tab(source: &str) -> Host {
    // Portable hosts admit the same list when it opens at the start.
    let source = source
        .replace(" scroll-start=\"end\"", "")
        .replace(
            "action append",
            "state chosen = false\n  action choose\n    chosen = !chosen\n  action append",
        )
        .replace(
            "button \"Append\"",
            r#"button "Choose" role="tab" aria-selected=chosen press=choose testId="choose"
      button "Append""#,
        );
    placement_host(&source)
}

#[cfg(exact_native)]
fn skip_role_change(host: &mut Host) {
    // The basic image publisher omits role state. Core advances under the same frame.
    let choose = host.target("choose");
    let inner = |host: &mut Host| {
        host.session()
            .images
            .inner_revision(choose.revision)
            .unwrap()
    };
    let before = inner(host);
    assert!(host.press(choose));
    assert!(unsafe { exact_images_run(host.0) });
    assert!(unsafe { exact_images_take(host.0) }.is_null());
    assert!(inner(host) > before);
}

#[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
#[test]
fn an_image_list_delivers_the_reveal_bound_to_its_append_once() {
    let source = include_str!("placement.contract")
        .replace("list virtualized", "list id=\"feed\" virtualized")
        .replace(
            "count = count + 2",
            "count = count + 2\n    scrollIntoView(\"feed\", 18, block=\"start\")",
        );
    let mut host = placement_host_with_tab(&source);
    host.publish();
    skip_role_change(&mut host);
    let append = host.target("append");
    assert!(host.press(append));
    assert!(unsafe { exact_images_run(host.0) });
    let raw = unsafe { exact_images_take(host.0) };
    assert!(!raw.is_null());
    let revision = unsafe { Box::from_raw(raw.cast::<Revision>()) };
    let h = revision.header;
    let inner = host.session().images.inner_revision(h.revision).unwrap();
    assert_ne!(inner, h.revision);
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    let drain = |shown: Acknowledgement| unsafe {
        acknowledge_host_commands(host.0, &shown, ptr::null_mut(), None)
    };
    assert_eq!(drain(ack), 0, "a frame in flight cannot deliver commands");
    assert!(unsafe { exact_images_acknowledge(host.0, &ack) });
    assert_eq!(
        drain(Acknowledgement {
            revision: inner,
            ..ack
        }),
        0
    );
    assert_eq!(
        drain(Acknowledgement {
            session: h.session + 1,
            ..ack
        }),
        0
    );
    assert_eq!(
        drain(Acknowledgement {
            generation: h.generation + 1,
            ..ack
        }),
        0
    );
    assert_eq!(
        drain(ack),
        1,
        "the image acknowledgement lost the row reveal"
    );
    assert_eq!(
        drain(ack),
        0,
        "the same acknowledgement replayed the reveal"
    );
}

#[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
#[test]
fn an_image_list_keeps_a_reveal_when_the_image_tables_do_not_change() {
    let source = include_str!("placement.contract")
        .replace("list virtualized", "list id=\"feed\" virtualized")
        .replace(
            "count = count + 2",
            "chosen = !chosen\n    scrollIntoView(\"feed\", 1, block=\"start\")",
        );
    let mut host = placement_host_with_tab(&source);
    host.publish();
    skip_role_change(&mut host);
    let append = host.target("append");
    assert!(host.press(append));
    assert!(unsafe { exact_images_run(host.0) });
    host.publish();
    let h = host.session().images.producer.snapshot().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(
        unsafe { acknowledge_host_commands(host.0, &ack, ptr::null_mut(), None) },
        1
    );
}

// UIKit answers a placement through the image publisher.
#[cfg(all(exact_native, not(exact_host_appkit)))]
#[test]
fn image_placement_answers_and_gestures_follow_the_displayed_revision() {
    let mut host = placement_host_with_tab(include_str!("placement.contract"));
    let raw = host.0;

    let snapshot = unsafe { snapshot::exact_snapshot_create() };
    let present = |host: &mut Host| unsafe {
        #[cfg(feature = "reports")]
        let revision = exact_images_take_paired(host.0);
        #[cfg(not(feature = "reports"))]
        let revision = exact_images_take(host.0);
        assert!(!revision.is_null(), "missing image publication");
        assert!(snapshot::exact_snapshot_apply(snapshot, revision));
        revision::exact_revision_release(revision);
        let h = *snapshot::exact_snapshot_header(snapshot);
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert!(exact_images_acknowledge(host.0, &ack));
        let node = host.target("feed").node;
        let item = snapshot::exact_snapshot_node(snapshot, node)
            .as_ref()
            .unwrap();
        let list = Target::new(h.revision, node, item.generation);
        let row = snapshot::exact_snapshot_row(
            snapshot,
            scene::Table::ScrollPlacement as u32,
            node.into(),
        );
        (
            h,
            list,
            row.cast::<scene::ScrollPlacement>().as_ref().copied(),
        )
    };
    let (h, list, row) = present(&mut host);
    assert!(row.is_none());
    let shown = unsafe { exact_images_shown_identity(host.0) };
    assert!(!shown.is_null());
    unsafe { captured::exact_shown_identity_release(shown) };
    skip_role_change(&mut host);
    let notice = |target: Target| unsafe {
        placed(
            raw,
            h.session,
            h.generation,
            &target,
            0,
            7,
            0,
            0.,
            0.,
            false,
        )
    };
    assert!(notice(list));
    let live = |host: &mut Host, on| {
        let engine = host.session().base.engine().unwrap();
        engine.engine.set_scroll_interactive(on);
    };
    live(&mut host, true);
    assert!(unsafe { scroll(raw, h.session, &list, 600., 600., true) });
    live(&mut host, false);
    let append = host.target("append");
    assert!(host.press(append));
    assert!(notice(list), "rest must drain the earlier append");

    let (h, list, row) = present(&mut host);
    let row = row.expect("an append while pinned must follow the end");
    assert_eq!((row.node, row.kind, row.input_epoch), (list.node, 0, 7));
    assert_ne!(row.sequence, 0);
    let answer = |target: Target| unsafe {
        placed(
            raw,
            h.session,
            h.generation,
            &target,
            row.sequence,
            row.input_epoch,
            row.run,
            row.total.into(),
            680.,
            false,
        )
    };
    let inner = host.session().images.inner_revision(h.revision).unwrap();
    assert_ne!(inner, list.revision);
    assert!(answer(Target::new(inner, list.node, list.generation)));
    assert!(
        unsafe { exact_images_take(host.0) }.is_null(),
        "an unpublished image revision retired the row"
    );
    assert!(answer(Target::new(
        list.revision,
        list.node,
        list.generation + 1
    )));
    assert!(
        unsafe { exact_images_take(raw) }.is_null(),
        "another mount retired the row"
    );
    assert!(answer(list));
    assert!(present(&mut host).2.is_none(), "the answered row survived");
    assert!(unsafe { exact_images_take(host.0) }.is_null());
    unsafe { snapshot::exact_snapshot_free(snapshot) };
}
