use super::*;
use crate::failure_tests::grid_engine;
use exact_scene::{NativeEvent, Target};

const DECK: &str = r#"keyframes fade
  from opacity=1
  to opacity=0

component App
  state log = ""
  state graded = false
  state away = false
  state count = 0
  action advance(n: number)
    log = `${log}${n}, `
  action grade
    let round = count + 1
    count = round
    graded = true
    motion("card", then=advance(round))
  action undo
    graded = false
  action tick
    log = `${log}tick, `
  action leave
    away = true
  action restore
    away = false
  action dismiss
    away = true
    motion("card", then=advance(8))
  action nowhere
    motion("missing", then=advance(9))
  view
    column
      button "Grade" testId="grade" press=grade
      button "Undo" testId="undo" press=undo
      button "Tick" testId="tick" press=tick
      button "Leave" testId="leave" press=leave
      button "Restore" testId="restore" press=restore
      button "Dismiss" testId="dismiss" press=dismiss
      button "Nowhere" testId="nowhere" press=nowhere
      text log
      if !away
        box id="card" testId="card" -exact-exit-animation="fade 200ms" height=40 opacity=(graded ? 0.5 : 1) margin-left=(graded ? 80 : 0) transition="opacity 200ms, translate 300ms"
"#;

/// The host's side of the boundary: the revision on the screen, and the tracks that each ticket
/// still waits for.
struct Screen {
    engine: CoreEngine,
    revision: u64,
    tracks: Vec<(u32, Vec<&'static str>)>,
}

impl Screen {
    fn open() -> Self {
        Self::with(DECK)
    }

    fn with(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        let mut engine = grid_engine(&plan, 7, 400.);
        engine.open("/").unwrap();
        let mut screen = Self {
            engine,
            revision: 0,
            tracks: Vec::new(),
        };
        assert!(screen.show(&[]).is_empty());
        screen
    }

    fn node(&mut self, id: &str) -> u32 {
        let test_id = id.to_owned();
        match self.engine.sync(Question::Find { test_id }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("{id}: {other:?}"),
        }
    }

    fn press(&mut self, id: &str) {
        let node = self.node(id);
        self.engine.post(Event::Press { node });
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    /// Shows the next revision, if there is one. The motions of each new ticket play `tracks`.
    fn show(&mut self, tracks: &[&'static str]) -> Vec<(u32, u32)> {
        let commands = if let Some(revision) = self.engine.take_revision().unwrap() {
            let h = revision.header;
            let shown = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(self.engine.acknowledge(shown), Verdict::Accepted);
            self.revision = h.revision;
            self.engine.take_acknowledged_host_commands(shown)
        } else {
            self.engine.take_host_commands()
        };
        let awaited = |command| match command {
            HostCommand::AwaitMotion(ticket, node) => (ticket, node),
            other => panic!("unexpected {other:?}"),
        };
        let tickets: Vec<_> = commands.into_iter().map(awaited).collect();
        let new = tickets.iter().map(|&(ticket, _)| (ticket, tracks.to_vec()));
        self.tracks.extend(new);
        tickets
    }

    /// Answers a ticket as of the revision on the screen.
    fn answer(&mut self, ticket: u32, outcome: &str) -> Verdict {
        self.engine.post(Event::Native {
            target: Target::new(self.revision, 1, 1),
            kind: NativeEvent::RevealEnd,
            request: ticket.into(),
            value: outcome.into(),
        });
        self.engine.run()
    }

    /// One track of a ticket has ended. The last one answers.
    fn end(&mut self, ticket: u32, track: &str) -> Option<Verdict> {
        let (_, left) = self.tracks.iter_mut().find(|t| t.0 == ticket).unwrap();
        left.retain(|t| *t != track);
        let last = left.is_empty();
        last.then(|| self.answer(ticket, "finished"))
    }

    fn log(&self) -> String {
        let log = self.engine.slot_by_name("log").unwrap();
        log.as_str().unwrap().to_owned()
    }
}

#[test]
fn the_last_track_runs_the_action_once_in_either_order() {
    for order in [["opacity", "layout"], ["layout", "opacity"]] {
        let mut screen = Screen::open();
        screen.press("grade");
        let [(ticket, node)] = screen.show(&["opacity", "layout"])[..] else {
            panic!("one ticket")
        };
        assert_eq!(screen.node("card"), node);
        // Another update does not touch the card.
        screen.press("tick");
        screen.show(&[]);
        assert_eq!(screen.end(ticket, order[0]), None);
        assert_eq!(screen.log(), "tick, ");
        assert_eq!(screen.end(ticket, order[1]), Some(Verdict::Accepted));
        assert_eq!(screen.log(), "tick, 1, ");
        for again in ["finished", "cancelled"] {
            assert_eq!(screen.answer(ticket, again), Verdict::Dropped);
        }
        assert_eq!(screen.answer(ticket, "arrived"), Verdict::Dropped);
        assert_eq!(screen.log(), "tick, 1, ");
    }
}

#[test]
fn a_ticket_without_a_motion_is_answered_after_its_turn() {
    let mut screen = Screen::open();
    screen.press("grade");
    screen.show(&[]);
    // The second press changes nothing on the card, and the third names no element.
    screen.press("grade");
    let [(again, 0)] = screen.show(&[])[..] else {
        panic!("one ticket")
    };
    screen.press("nowhere");
    let [(nowhere, 0)] = screen.show(&[])[..] else {
        panic!("a ticket for no element")
    };
    assert_eq!(screen.log(), "");
    assert_eq!(screen.answer(again, "finished"), Verdict::Accepted);
    assert_eq!(screen.answer(nowhere, "finished"), Verdict::Accepted);
    assert_eq!(screen.log(), "2, 9, ");
}

#[test]
fn a_motion_that_another_update_took_over_never_runs_its_action() {
    let mut screen = Screen::open();
    screen.press("grade");
    let first = screen.show(&["opacity"])[0].0;
    screen.press("undo");
    screen.show(&[]);
    assert_eq!(screen.answer(first, "cancelled"), Verdict::Dropped);
    assert_eq!(screen.answer(first, "finished"), Verdict::Dropped);
    screen.press("grade");
    let second = screen.show(&["opacity"])[0].0;
    assert_ne!(first, second);
    assert_eq!(screen.end(second, "opacity"), Some(Verdict::Accepted));
    assert_eq!(screen.log(), "2, ");
}

#[test]
fn an_answer_from_before_a_change_of_the_element_is_stale() {
    // The host answers while a revision that it has not shown is on its way.
    for (change, runs) in [("undo", false), ("leave", false), ("tick", true)] {
        let mut screen = Screen::open();
        screen.press("grade");
        let ticket = screen.show(&["opacity"])[0].0;
        screen.press(change);
        let revision = screen.engine.take_revision().unwrap().unwrap().header;
        let log = screen.log();
        let verdict = screen.end(ticket, "opacity").unwrap();
        let ran = screen.log() != log;
        assert_eq!(
            (ran, verdict == Verdict::Accepted),
            (runs, runs),
            "{change}"
        );
        assert!(revision.revision > screen.revision);
    }
    // An answer from after the change is the host's to give.
    let mut screen = Screen::open();
    screen.press("grade");
    let ticket = screen.show(&["opacity"])[0].0;
    screen.press("leave");
    screen.show(&[]);
    assert_eq!(screen.end(ticket, "opacity"), Some(Verdict::Accepted));
}

#[test]
fn a_refused_revision_takes_its_tickets_with_it() {
    let mut screen = Screen::open();
    screen.press("grade");
    let h = screen.engine.take_revision().unwrap().unwrap().header;
    let shown = Acknowledgement::new(h.session, h.revision, h.generation);
    screen.engine.refuse(shown);
    assert!(screen.engine.window.motions.is_empty());
    assert!(screen.show(&[]).is_empty());
}

#[test]
fn refusing_a_revision_that_is_on_the_screen_keeps_its_ticket() {
    let mut screen = Screen::open();
    screen.press("grade");
    let h = screen.engine.take_revision().unwrap().unwrap().header;
    let shown = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(screen.engine.acknowledge(shown), Verdict::Accepted);
    assert_eq!(screen.engine.refuse(shown), Verdict::OutOfOrder);
    screen.revision = h.revision;
    let [HostCommand::AwaitMotion(ticket, _)] =
        screen.engine.take_acknowledged_host_commands(shown)[..]
    else {
        panic!("one ticket")
    };
    assert_eq!(screen.answer(ticket, "finished"), Verdict::Accepted);
    assert_eq!(screen.answer(ticket, "finished"), Verdict::Dropped);
    assert_eq!(screen.log(), "1, ");
}

#[test]
fn a_motion_refuses_the_outcome_of_a_reveal_and_waits_for_its_own() {
    let mut screen = Screen::open();
    screen.press("grade");
    let ticket = screen.show(&["opacity"])[0].0;
    for outcome in ["arrived", "removed", "selected 1 2"] {
        assert_eq!(screen.answer(ticket, outcome), Verdict::AppRefused);
        assert_eq!(screen.log(), "");
    }
    assert_eq!(screen.end(ticket, "opacity"), Some(Verdict::Accepted));
    assert_eq!(screen.log(), "1, ");
    assert!(screen.engine.window.motions.is_empty());
}

#[test]
fn an_exit_belongs_only_to_the_revision_that_removed_the_card() {
    let mut screen = Screen::open();
    let card = screen.node("card");
    screen.press("dismiss");
    let (ticket, node) = screen.show(&["exit"])[0];
    assert_eq!(node, card);
    screen.press("dismiss");
    assert_eq!(screen.show(&[])[0].1, 0);
    assert_eq!(screen.end(ticket, "exit"), Some(Verdict::Accepted));
    assert_eq!(screen.log(), "8, ");
}

#[test]
fn an_exit_that_finishes_before_the_restore_is_published_answers_once() {
    let mut screen = Screen::open();
    screen.press("dismiss");
    let (ticket, _) = screen.show(&["exit"])[0];
    screen.press("restore");
    assert_eq!(screen.end(ticket, "exit"), Some(Verdict::Accepted));
    screen.show(&[]);
    assert_eq!(screen.answer(ticket, "finished"), Verdict::Dropped);
    assert_eq!(screen.log(), "8, ");
}

#[test]
fn restoring_the_card_during_its_exit_retires_the_answer() {
    let mut screen = Screen::open();
    screen.press("dismiss");
    let (ticket, _) = screen.show(&["exit"])[0];
    screen.press("restore");
    screen.show(&[]);
    assert_eq!(screen.end(ticket, "exit"), Some(Verdict::Dropped));
    assert_eq!(screen.log(), "");
}

#[test]
fn an_exit_is_found_by_the_id_that_the_card_had_last() {
    // Neither change writes the card's animation again.
    for (id, twin, change) in [
        (
            r#""card""#,
            r#"      if !changed
        box id="card" height=10
"#,
            "a duplicate leaves",
        ),
        (r#"(changed ? "card" : "old")"#, "", "the id changes"),
    ] {
        let source = DECK
            .replace(r#"id="card" testId"#, &format!("id={id} testId"))
            .replace(
                "  state count = 0",
                "  state changed = false\n  state count = 0",
            )
            .replace("    log = `${log}tick, `", "    changed = true")
            + twin;
        let mut screen = Screen::with(&source);
        let card = screen.node("card");
        screen.press("tick");
        screen.show(&[]);
        screen.press("dismiss");
        assert_eq!(screen.show(&["exit"])[0].1, card, "{change}");
    }
}

#[test]
fn an_exit_that_leaves_with_its_parent_never_runs_its_action() {
    let source = DECK.replace(
        "      if !away\n        box",
        "      if !graded\n        column\n          if !away\n            box",
    );
    let mut screen = Screen::with(&source);
    screen.press("dismiss");
    let (ticket, node) = screen.show(&["exit"])[0];
    assert_ne!(node, 0);
    screen.press("grade");
    screen.show(&[]);
    assert_eq!(screen.end(ticket, "exit"), Some(Verdict::Dropped));
    assert_eq!(screen.log(), "");
}

#[test]
fn playback_that_the_system_discards_still_runs_the_action() {
    let mut screen = Screen::open();
    screen.press("grade");
    let ticket = screen.show(&["opacity"])[0].0;
    screen.press("tick");
    screen.show(&[]);
    assert_eq!(screen.answer(ticket, "cancelled"), Verdict::Accepted);
    assert_eq!(screen.log(), "tick, 1, ");
}

#[test]
fn a_push_from_another_element_takes_over_no_motion_of_the_card() {
    // The first line of the log pushes the card down. A new height starts a track of its own.
    let timed = DECK.replace("translate 300ms", "height 300ms");
    let grown = timed.replace("height=40", "height=(log == \"tick, \" ? 60 : 40)");
    assert_ne!(timed, grown);
    for (source, verdict) in [
        (DECK, Verdict::Accepted),
        (&timed, Verdict::Accepted),
        (&grown, Verdict::Dropped),
    ] {
        for outcome in ["finished", "cancelled"] {
            let mut screen = Screen::with(source);
            screen.press("grade");
            let ticket = screen.show(&["opacity"])[0].0;
            screen.press("tick");
            let card = screen.node("card");
            let pushed = screen.engine.take_revision().unwrap().unwrap();
            assert!(pushed.nodes.iter().any(|row| row.node == card));
            assert_eq!(screen.answer(ticket, outcome), verdict, "{outcome}");
        }
    }
}

#[test]
fn restart_session_discards_unfinished_motions() {
    let mut screen = Screen::open();
    screen.press("grade");
    screen.show(&["opacity"]);
    let engine = &mut screen.engine;
    assert_eq!(engine.window.motions.len(), 1);
    engine
        .window
        .pending_host_commands
        .push(HostCommand::RestartSession("/".into()));
    assert!(matches!(
        engine.take_host_commands()[..],
        [HostCommand::RestartSession(_)]
    ));
    assert!(engine.window.motions.is_empty());
}
