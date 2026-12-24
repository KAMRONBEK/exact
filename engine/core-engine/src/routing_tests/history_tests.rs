use super::*;

const HISTORY: &str =
    include_str!("../../../../apple/tool/tests/navigation/native_history.contract");

fn history(source: &str) -> (Host, Vec<Entry>) {
    let plan = contract::compile(source).unwrap();
    let mut h = Host::new(&plan);
    h.engine.select_back_guards().unwrap();
    h.engine.open("/").unwrap();
    push_history(&mut h.engine);
    assert!(h.apply(&Op::Present).starts_with("taken"));
    let entries: Vec<_> = h.scene.entries().iter().map(|(e, _)| *e).collect();
    assert_eq!(entries.len(), 5);
    (h, entries)
}

fn push_history(engine: &mut CoreEngine) {
    let (routes, value) = engine.session.as_ref().unwrap().route().unwrap();
    let mut router = routes.router(value).unwrap();
    for url in ["/detail", "/detour", "/detail", "/"] {
        let (next, refusal) = exact_route::push(&routes.table, router, url);
        assert_eq!(refusal, None);
        router = next;
    }
    assert_eq!(engine.set_router(router), Verdict::Accepted);
}

#[test]
fn history_chooses_the_exact_ancestor_in_one_turn() {
    let (mut h, entries) = history(HISTORY);
    let header = h.scene.header;
    let shown = Acknowledgement::new(header.session, header.revision, header.generation);
    let before = h.engine.log.turns.len();
    let event = traversal(&entries, header);
    assert_eq!(h.engine.post(event.clone()), Verdict::Queued);
    assert_eq!(h.engine.run(), Verdict::Accepted);
    assert_eq!(h.engine.log.turns.len(), before + 1);
    assert_eq!(h.engine.run(), Verdict::Idle);
    assert!(h.apply(&Op::Present).starts_with("taken"));
    assert_eq!(h.scene.header.revision, shown.revision + 1);
    assert_eq!(h.engine.url(), "/detail");
    let visits: Vec<_> = h.scene.entries().iter().map(|(e, _)| e.visit).collect();
    assert_eq!(visits, [entries[0].visit, entries[1].visit]);
    assert!(h.engine.take_revision().unwrap().is_none());
    assert_eq!(h.engine.post(event), Verdict::Queued);
    assert_eq!(h.engine.run(), Verdict::Dropped);
}

#[test]
fn history_refuses_stale_or_foreign_traversals_and_checks_each_departing_visit() {
    let guard = HISTORY.replace(
        "text \"Detour\"",
        "button \"Stay\" id=\"back\" disabled=true press=show",
    );
    let modal = HISTORY.replace("detour \"/detour\"", "detour \"/detour\" modal");
    for source in [HISTORY, &guard, &modal] {
        let (mut h, entries) = history(source);
        let [_, target, skipped, _, top] = entries.as_slice() else {
            unreachable!()
        };
        let header = h.scene.header;
        let shown = Acknowledgement::new(header.session, header.revision, header.generation);
        let mut reject = |shown, outlet, source, destination| {
            let event = Event::Traverse {
                shown,
                outlet,
                source,
                destination,
            };
            assert_eq!(h.engine.post(event), Verdict::Queued);
            assert_eq!(h.engine.run(), Verdict::Dropped);
            assert!(h.engine.take_revision().unwrap().is_none());
            assert_eq!(h.engine.url(), "/");
        };
        if source == HISTORY {
            for stale in [
                Acknowledgement {
                    session: shown.session + 1,
                    ..shown
                },
                Acknowledgement {
                    generation: shown.generation + 1,
                    ..shown
                },
                Acknowledgement {
                    revision: shown.revision - 1,
                    ..shown
                },
            ] {
                reject(stale, top.outlet, top.visit, target.visit);
            }
            reject(shown, top.outlet + 1, top.visit, target.visit);
            reject(shown, top.outlet, skipped.visit, target.visit);
            reject(shown, top.outlet, top.visit, top.visit);
            reject(shown, top.outlet, top.visit, u64::MAX);
        } else {
            assert!(!top.back_guarded());
            if source == guard {
                assert!(skipped.back_guarded());
            } else {
                assert_ne!(skipped.modal_group, target.modal_group);
            }
            reject(shown, top.outlet, top.visit, target.visit);
        }
    }
}

#[test]
fn history_obeys_back_controls_shared_by_the_outlet() {
    for disabled in [true, false] {
        let source = HISTORY.replace(
            "      for e",
            &format!(
                "      button \"Stay\" id=\"back\" disabled={disabled} press=show\n      for e"
            ),
        );
        let (mut h, entries) = history(&source);
        assert!(!entries[4].back_guarded());
        assert!(h.engine.find_active_back_guard().is_some());
        let event = traversal(&entries, h.scene.header);
        assert_eq!(h.engine.post(event), Verdict::Queued);
        assert_eq!(h.engine.run(), Verdict::Dropped);
        assert!(h.engine.take_revision().unwrap().is_none());
    }
}

#[test]
fn history_accepts_cancelled_edits_but_refuses_pending_changes() {
    let source = HISTORY
        .replace(
            "  action show:",
            "  state locked = false\n  action toggle:\n    locked = !locked\n  action show:",
        )
        .replace(
            "      for e",
            "      button \"Toggle\" testId=\"toggle\" press=toggle\n      for e",
        )
        .replace("button press=show", "button disabled=locked press=show");
    let (mut h, entries) = history(&source);
    let event = traversal(&entries, h.scene.header);
    assert_eq!(h.apply(&Op::Press("toggle")), "(Queued, Accepted)");
    assert_eq!(h.engine.post(event.clone()), Verdict::Queued);
    assert_eq!(h.engine.run(), Verdict::Dropped);
    assert_eq!(h.apply(&Op::Press("toggle")), "(Queued, Accepted)");
    assert!(h.engine.take_revision().unwrap().is_none());
    assert_eq!(h.engine.post(event), Verdict::Queued);
    assert_eq!(h.engine.run(), Verdict::Accepted);
    assert_eq!(h.engine.url(), "/detail");
}

fn traversal(entries: &[Entry], h: exact_scene::Header) -> Event {
    Event::Traverse {
        shown: Acknowledgement::new(h.session, h.revision, h.generation),
        outlet: entries[4].outlet,
        source: entries[4].visit,
        destination: entries[1].visit,
    }
}

#[cfg(all(exact_canvas_draw, feature = "canvas-draw"))]
#[test]
fn history_uses_the_core_revision_behind_a_drawing() {
    use exact_engine_api::{DrawList, DrawSession, Draws, Reply};
    let source = HISTORY.replace(
        "      for e",
        "      canvas surface=chart(1) width=120 height=80\n      for e",
    );
    let plan = contract::compile(&source).unwrap();
    let core = Host::new(&plan).engine;
    let mut engine = CoreDrawing::new(core, DrawSession::new(7).advance(), &["chart"], 1.).unwrap();
    engine.open("/").unwrap();
    let present = |e: &mut CoreDrawing, only| {
        let frame = e.take_canvas_revision().unwrap().unwrap();
        assert_eq!(e.drawing_only(), only);
        assert_eq!(
            e.acknowledge_canvas(&frame.acknowledgement),
            Verdict::Accepted
        );
        frame.scene.header
    };
    present(&mut engine, false);
    let draw = engine.take_draws().unwrap().pop().unwrap();
    let reply = Reply::Drawn(Ok(DrawList {
        lists: vec![],
        wants_frame: false,
    }));
    assert_eq!(engine.deliver(&draw.capability, reply), Verdict::Accepted);
    present(&mut engine, true);
    push_history(&mut engine);
    let shown = present(&mut engine, false);
    let scene = engine.view.scene.snapshot();
    let entries: Vec<_> = scene.entries().iter().map(|(e, _)| *e).collect();
    assert_ne!(shown.revision, scene.header.revision);
    for (header, expected) in [(scene.header, Verdict::Dropped), (shown, Verdict::Accepted)] {
        assert_eq!(engine.post(traversal(&entries, header)), Verdict::Queued);
        assert_eq!(engine.run(), expected);
    }
    assert_eq!(engine.url(), "/detail");
}
