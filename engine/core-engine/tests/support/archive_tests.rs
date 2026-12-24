use super::*;
use exact_engine_api::Verdict::{Accepted, Dropped, Queued};

const ARCHIVE: &str = include_str!("archive.contract");

fn open(source: &str) -> Host {
    let plan = contract::compile(source).unwrap();
    let mut input = crate::failure_tests::test_host(Viewport {
        width: 360.,
        height: 640.,
        font: 16.,
    });
    input.column = exact_core_plan::StyleColumn::Ios;
    let mut links = exact_core_link::dynamic(input.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let mut host = Host::new(&plan);
    host.engine = CoreEngine::selected(&plan, 7, input, links).unwrap();
    host.engine.open("/").unwrap();
    settle(&mut host).unwrap();
    host
}

fn press(h: &mut Host, name: &str) -> Verdict {
    let node = h.node(name);
    assert_eq!(h.engine.post(Event::Press { node }), Queued);
    let result = h.engine.run();
    settle(h).unwrap();
    result
}

fn fail(h: &mut Host) {
    let [request] = h.engine.take_work().try_into().ok().expect("one POST");
    assert_eq!(request.body, br#"{"keys":["B"]}"#);
    let failure = Reply::Response {
        status: 500,
        headers: vec![],
        body: vec![],
    };
    assert_eq!(h.engine.deliver(&request.capability, failure), Accepted);
    settle(h).unwrap();
}

fn close(h: &mut Host, name: &str) -> Option<(u32, f32)> {
    let mut node = h.node(name);
    if name == "second" {
        node = h.scene.parent(node).unwrap();
    }
    h.scene
        .row::<exact_scene::ScrollPosition>(node)
        .map(|(row, _)| (row.axes, row.left))
}

#[test]
fn generated_delete_waits_for_its_own_reply() {
    let mut h = open(ARCHIVE);
    let closed = Some((1, 0.));
    assert_eq!(close(&mut h, "second"), closed);
    assert_eq!(press(&mut h, "archive-B"), Accepted);
    assert_eq!(press(&mut h, "insert"), Accepted);
    assert_eq!(close(&mut h, "row-B"), None);
    assert_eq!(close(&mut h, "second"), closed);
    fail(&mut h);
    assert_eq!(close(&mut h, "row-B"), closed);
    assert_eq!(close(&mut h, "row-A"), None);
    for _ in 0..2 {
        assert_eq!(press(&mut h, "second-delete"), Accepted);
        assert_eq!(close(&mut h, "second"), None);
        assert_eq!(press(&mut h, "second-delete"), Dropped);
        fail(&mut h);
        assert_eq!(close(&mut h, "second"), closed);
    }
}

#[test]
fn wrapped_conditional_swipe_closes_on_failure() {
    let source = ARCHIVE.replace(
        "              button \"Archive\"",
        "              row:\n                if visible:\n                  button \"Archive\"",
    );
    let mut h = open(&source);
    assert_eq!(press(&mut h, "archive-B"), Accepted);
    fail(&mut h);
    assert_eq!(close(&mut h, "row-B"), Some((1, 0.)));
}

#[test]
fn a_settled_action_does_not_mask_another_pending_one() {
    let source = ARCHIVE.replace("  action archive", "  mutation marked as shape string\n  action flag(e: ListActionEvent):\n    send marked = archiveCards(e.keys)\n  action archive")
        .replace("swipeContent=", "swipeLeading=\"flag\" swipeContent=")
        .replace("              row id=", "              button \"Flag\" id=\"flag\" testId=`flag-${card}` press=flag\n              row id=");
    let mut h = open(&source);
    for action in ["flag-B", "archive-B", "flag-B"] {
        assert_eq!(press(&mut h, action), Accepted);
        assert_eq!(close(&mut h, "row-B"), None, "{action}");
        fail(&mut h);
        assert_eq!(close(&mut h, "row-B"), Some((1, 0.)));
    }
}

#[test]
fn synchronous_confirmation_repeats_on_a_surviving_key() {
    let mut h = open(&ARCHIVE.replace("    send saved = archiveCards(e.keys)", ""));
    let mut previous = None;
    for _ in 0..3 {
        assert_eq!(press(&mut h, "archive-B"), Accepted);
        let next = close(&mut h, "row-B");
        assert_ne!(next, previous);
        assert!(matches!(next, Some((1,x)) if x <= 0.));
        previous = next;
    }
}

#[test]
fn pending_and_authored_disablement_share_the_same_look() {
    let mut h = open(&ARCHIVE.replace("testId=`other-${card}`", "testId=`other-${card}` background-color=\"-exact-system-red\" opacity=1:\n                  :disabled:\n                    opacity=0.5"));
    let opacity = |h: &mut Host| {
        let id = h.node("other-B");
        h.scene
            .row::<exact_scene::Effect>(id)
            .map_or(1., |(e, _)| e.opacity)
    };
    assert_eq!(opacity(&mut h), 1.);
    assert_eq!(press(&mut h, "archive-B"), Accepted);
    assert_eq!(opacity(&mut h), 0.5);
    fail(&mut h);
    assert_eq!(opacity(&mut h), 1.);
}
