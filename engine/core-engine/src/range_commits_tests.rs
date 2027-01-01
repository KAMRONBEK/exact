use super::*;
use crate::failure_tests::grid_engine;
use exact_scene::NativeEvent;

const APP: &str = r#"component App
  state note = "xxab"
  state pending: TextRange? = none
  state log = ""
  mutation result as shape RangeResult then landed
  action remember(range: TextRange)
    pending = some(range)
  action look(e: MouseEvent)
    log = `${log}at ${e.clientX}, `
  action landed
    match result
      some(r)
        match r.range
          some(range)
            log = `${log}${r.status} ${range.start}-${range.end}, `
            pending = some(range)
          none
            log = `${log}${r.status}, `
      none
        log = `${log}?, `
  action check
    match pending
      some(range)
        send result = commitTextRange(range=range, replacement=none)
      none
        log = "nothing"
  action save
    match pending
      some(range)
        send result = commitTextRange(range=range, replacement=some("🙂"))
      none
        log = "nothing"
  view
    column
      textarea id="note" aria-label="Note" bind=note selectionchange=remember
      Edit(pick=remember, look=look)
      button "Check" id="check" press=check
      button "Save" id="save" press=save
component Edit(pick: action(TextRange), look: action(MouseEvent))
  view
    row
      input id="word" type="text" aria-label="Word" value="xxab"
      button "Edit" id="edit" aria-controls="word" -exact-menu="selection" press=pick
      button "Look" id="look" aria-controls="word" -exact-menu="selection" press=look
      button "Only" id="only" aria-controls="word" -exact-menu="selection only" press=pick
      button "Help" id="help" aria-controls="word" -exact-menu="selection" command="show-modal" commandfor="more"
      dialog id="more" aria-label="More"
        text "More"
"#;

struct App {
    host: CoreEngine,
    revision: u64,
}

impl App {
    fn node(&self, id: &str) -> u32 {
        self.host.command_targets()[id].node
    }

    /// Post one native event, show what it changed and take what the editor has to do.
    fn post(
        &mut self,
        id: &str,
        kind: NativeEvent,
        request: u64,
        value: &str,
    ) -> (Verdict, Vec<HostCommand>) {
        self.host.post(Event::Native {
            target: exact_scene::Target::new(self.revision, self.node(id), 1),
            kind,
            request,
            value: value.into(),
        });
        (self.host.run(), self.show())
    }

    fn show(&mut self) -> Vec<HostCommand> {
        let Some(next) = self.host.take_revision().unwrap() else {
            return self.host.take_host_commands();
        };
        let h = next.header;
        self.revision = h.revision;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(self.host.acknowledge(ack), Verdict::Accepted);
        self.host.take_acknowledged_host_commands(ack)
    }

    fn commit(&mut self, button: &str) -> RangeCommit {
        let commands = self.post(button, NativeEvent::Activate, 0, "").1;
        let [HostCommand::CommitRange(commit)] = &commands[..] else {
            panic!("no commit: {commands:?}");
        };
        (**commit).clone()
    }

    fn answer(&mut self, ticket: u64, value: &str) -> Verdict {
        self.post("note", NativeEvent::RangeCommit, ticket, value).0
    }

    fn log(&self) -> String {
        let log = self.host.slot_by_name("log").unwrap();
        log.as_str().unwrap().to_owned()
    }
}

fn open() -> App {
    open_with(APP)
}

fn open_with(source: &str) -> App {
    let plan = contract::compile(source).unwrap();
    let mut app = App {
        host: grid_engine(&plan, 7, 180.),
        revision: 0,
    };
    app.host.open("/").unwrap();
    app.show();
    app
}

#[test]
fn only_the_matching_command_can_settle_a_share() {
    let mut app = open_with(
        r#"component App:
  state log = ""
  mutation outcome as shape string then landed
  action landed(value: string):
    log = `${log}${value}`
  action send:
    send outcome = share(text="Review", html="<b>Review</b>")
  view:
    button "Share" press=send id="send"
"#,
    );
    let send = |app: &mut App| {
        let commands = app.post("send", NativeEvent::Activate, 0, "").1;
        let [HostCommand::ShareTicket(ticket), HostCommand::Share(Some(item))] = &commands[..]
        else {
            panic!("{commands:?}")
        };
        assert_eq!(item.origin, Some(app.node("send")));
        assert_eq!(item.html, "<b>Review</b>");
        assert!(app.host.take_calls().is_empty());
        *ticket
    };
    let ticket = send(&mut app);
    let answer = |app: &mut App, ticket, value: &str| {
        app.post("send", NativeEvent::ShareEnd, ticket, value).0
    };
    assert_eq!(
        app.post("send", NativeEvent::RangeCommit, ticket, "stale")
            .0,
        Verdict::Dropped
    );
    assert_eq!(answer(&mut app, ticket, "chosen"), Verdict::AppRefused);
    assert_eq!(answer(&mut app, ticket, "completed"), Verdict::Accepted);
    assert_eq!(answer(&mut app, ticket, "cancelled"), Verdict::Dropped);
    assert_eq!(app.log(), "completed");
}

#[test]
fn a_share_waits_through_navigation_but_cannot_answer_another_login() {
    let source = r#"routes nav:
  home "/":
    secret "/secret":
      when signedIn else redirect login
  login "/login"

component App:
  state signedIn = true
  state log = ""
  mutation outcome as shape string queue then landed
  derive busy = pending(outcome)
  action landed(value: string):
    log = value
  action send:
    send outcome = share(text="Review")
  action leave:
    signedIn = false
    nav = reset(nav, "/login")
  view:
    column:
      button "Share" press=send id="send"
      button "Leave" press=leave id="leave"
      if busy:
        text "Waiting"
"#;
    let busy = |app: &App| app.host.derive_by_name("busy") == Some(&Value::Bool(true));
    let plain = source.replace("      when signedIn else redirect login\n", "");
    let shared = ExactApp::new(contract::compile(source).unwrap());
    for (guarded, sibling) in [(true, false), (true, true), (false, false)] {
        let mut app = open_with(if guarded { source } else { &plain });
        if sibling {
            app.host.attach_app(shared.clone(), true, || {});
        }
        let commands = app.post("send", NativeEvent::Activate, 0, "").1;
        let [HostCommand::ShareTicket(ticket), HostCommand::Share(_)] = commands[..] else {
            panic!("{commands:?}");
        };
        assert!(busy(&app));
        if guarded {
            assert!(app.post("send", NativeEvent::Activate, 0, "").1.is_empty());
        }
        if sibling {
            shared.broadcast_fence(9, "/login".into());
            assert!(app.host.sync_auth_fence());
            assert!(app.show().is_empty());
        } else {
            assert_eq!(
                app.post("leave", NativeEvent::Activate, 0, "").0,
                Verdict::Accepted
            );
        }
        assert_eq!(busy(&app), !guarded);
        assert_eq!(app.host.url(), "/login");
        let verdict = app
            .post("send", NativeEvent::ShareEnd, ticket, "completed")
            .0;
        assert_eq!(
            verdict,
            if guarded {
                Verdict::Dropped
            } else {
                Verdict::Accepted
            }
        );
        assert_eq!(app.log(), if guarded { "" } else { "completed" });
    }
    let mut app = open_with(&source.replace(
        "    signedIn = false",
        "    send outcome = share(text=\"Review\")\n    signedIn = false",
    ));
    let (_, commands) = app.post("leave", NativeEvent::Activate, 0, "");
    assert_eq!(app.host.url(), "/login");
    assert!(commands.is_empty(), "{commands:?}");
    assert!(!busy(&app));
}

#[test]
fn a_range_returns_to_its_editor_and_the_answer_settles_the_mutation() {
    let mut app = open();

    // A host that cannot name the text gives the action nothing.
    let select = |name: &str| format!("1 3 none change{name}\nxxab");
    let unnamed = app.post("note", NativeEvent::SelectionChange, 1, &select(""));
    assert_eq!(unnamed.0, Verdict::Dropped);
    let named = app.post("note", NativeEvent::SelectionChange, 2, &select(" #4.9.7"));
    assert_eq!(named.0, Verdict::Accepted);

    let checked = app.commit("check");
    let expected = RangeCommit {
        ticket: checked.ticket,
        text: [4, 9, 7],
        offsets: [1, 3],
        replacement: None,
    };
    assert_eq!(checked, expected);
    // No carrier sees the send that the editor answers.
    assert!(app.host.take_calls().is_empty());
    let (current, applied) = ("current 1 3 #4.9.7", "applied 1 3 #4.9.8");
    let ticket = checked.ticket;
    assert_eq!(app.answer(ticket + 1, current), Verdict::Dropped);
    assert_eq!(app.answer(ticket, "current 1"), Verdict::AppRefused);
    assert_eq!(app.answer(ticket, "unknown"), Verdict::AppRefused);
    assert_eq!(app.answer(ticket, current), Verdict::Accepted);
    assert_eq!(app.answer(ticket, current), Verdict::Dropped);

    // The inserted range is a new range of the text that the edit left.
    let saved = app.commit("save");
    assert_eq!(saved.replacement.as_deref(), Some("🙂"));
    assert_eq!(app.answer(saved.ticket, applied), Verdict::Accepted);
    let again = app.commit("save");
    assert_eq!(again.text, [4, 9, 8]);
    assert_eq!(app.answer(again.ticket, "stale"), Verdict::Accepted);
    assert_eq!(app.log(), "current 1-3, applied 1-3, stale, ");
}

#[test]
fn a_selection_action_gives_the_range_to_the_handler_that_takes_one() {
    let mut app = open();
    let mut press = |id: &str, value: &str| {
        assert_eq!(
            app.post(id, NativeEvent::Activate, 0, value).0,
            Verdict::Accepted,
            "{id}"
        );
        let commit = app.commit("check");
        assert_eq!(app.answer(commit.ticket, "stale"), Verdict::Accepted);
        (commit.text, commit.offsets)
    };
    // From the selection menu, and from a click on the button in the page.
    assert_eq!(press("edit", " 2 3 #8.9.7"), ([8, 9, 7], [2, 3]));
    assert_eq!(
        press("edit", "30,40,0,1,5,6 1 3 #8.9.7"),
        ([8, 9, 7], [1, 3])
    );
    assert_eq!(press("only", " 2 3 #8.9.7"), ([8, 9, 7], [2, 3]));
    // The other actions of the same menu keep what they had.
    assert_eq!(
        press("look", "30,40,0,1,5,6 2 3 #8.9.7"),
        ([8, 9, 7], [2, 3])
    );
    // A press without an editor gives a range that no editor accepts.
    assert_eq!(press("edit", ""), ([0, 0, 0], [0, 0]));
    let help = app.post("help", NativeEvent::Activate, 0, " 2 3 #8.9.7");
    assert_eq!(help.0, Verdict::Accepted);
    assert_eq!(app.log(), "stale, stale, stale, at 30, stale, stale, ");
}

#[test]
fn enclosing_offsets_keep_the_edit_name_and_never_round_or_clip() {
    let request = |start, end| {
        let args = Value::list(vec![
            range([4, 5], "8.9.7"),
            Value::NONE,
            Value::Number(start),
            Value::Number(end),
        ]);
        let commit = RangeCommit::new(11, &args.to_bytes()).unwrap();
        assert_eq!(commit.text, [8, 9, 7]);
        assert_eq!(commit.ticket, 11);
        assert!(commit.replacement.is_none());
        commit.offsets
    };
    assert_eq!(request(3., 6.), [3, 6]);
    assert_eq!(request(4., 5.), [4, 5]);
    for (start, end) in [
        (5., 6.),
        (3., 4.),
        (5., 3.),
        (-1., 5.),
        (3.5, 5.),
        (3., 5.5),
        (0., u32::MAX as f64 + 1.),
    ] {
        let [a, b] = request(start, end);
        assert!(a > b, "{start}..{end} became {a}..{b}");
    }
}

#[test]
fn restart_session_discards_waiting_window_intents_and_command_calls() {
    let mut app = open_with(
        r#"routes nav:
  home "/"
  login "/login"
component App:
  mutation outcome as shape string
  action send:
    openWindow(path("home"))
    send outcome = share(text="Review")
  view:
    button "Share" press=send id="send"
"#,
    );
    let (_, commands) = app.post("send", NativeEvent::Activate, 0, "");
    assert!(matches!(
        commands[..],
        [HostCommand::ShareTicket(_), HostCommand::Share(_)]
    ));
    let waiting = |host: &CoreEngine| (host.window.intents.len(), host.window.command_calls.len());
    assert_eq!(waiting(&app.host), (1, 1));
    app.host
        .window
        .pending_host_commands
        .push(HostCommand::RestartSession("/login".into()));
    assert!(matches!(
        app.host.take_host_commands()[..],
        [HostCommand::RestartSession(_)]
    ));
    assert_eq!(waiting(&app.host), (0, 0));
}

#[cfg(exact_reader_selection)]
#[test]
fn a_reader_press_supplies_the_selection_only_to_an_unbound_parameter() {
    let press = |action: &str, handler: &str| {
        let mut app = open_with(&format!(
            r#"component App:
  state id = "second"
  state log = ""
  action {action}
  view:
    column:
      iframe "/chapter.html" id="chapter" sandbox="" height=120
      button "Mark Read" id="mark" aria-controls="chapter" -exact-menu="selection" press={handler}
      text log
"#
        ));
        let value = "selection 5 10 none change 10 20 40 16\n漢字";
        let verdict = app.post("mark", NativeEvent::Activate, 0, value).0;
        (verdict, app.log())
    };
    assert_eq!(
        [
            press("mark:\n    log = \"read\"", "mark"),
            press("mark(chapter: string):\n    log = chapter", "mark(id)"),
            press(
                "mark(s: Selection):\n    log = `${s.start}-${s.end}: ${s.text} (${s.rects.length})`",
                "mark",
            ),
        ],
        ["read", "second", "5-10: 漢字 (1)"].map(|text| (Verdict::Accepted, text.to_owned()))
    );
}

#[test]
fn sibling_login_withdraws_an_undelivered_edit() {
    let source = APP.replace("RangeResult then", "RangeResult queue then");
    let mut app = open_with(&source);
    let shared = ExactApp::new(contract::compile(&source).unwrap());
    app.host.attach_app(shared.clone(), true, || {});
    app.post(
        "note",
        NativeEvent::SelectionChange,
        2,
        "1 3 none change #4.9.7\nxxab",
    );
    for _ in 0..2 {
        app.host.post(Event::Native {
            target: exact_scene::Target::new(app.revision, app.node("save"), 1),
            kind: NativeEvent::Activate,
            request: 0,
            value: String::new(),
        });
        assert_eq!(app.host.run(), Verdict::Accepted);
    }
    app.host.collect_range_commits();
    assert_eq!(app.host.window.command_calls.len(), 1);
    let next = app.host.next_ticket();
    shared.broadcast_fence(9, "/".into());
    assert!(app.host.sync_auth_fence());
    assert_eq!(app.host.next_ticket(), next);
    assert!(app.show().is_empty());
    assert!(app.host.window.command_calls.is_empty());
}
