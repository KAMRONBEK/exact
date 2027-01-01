//! The clipboard in the window of an account (LLP 1231.000 D23, D29).
use super::*;
use crate::desktop::origin::tests::clipboard::{share, Sent};
use crate::providers::{tests::clipboard_provider, Package, Services};
use exact_engine_api::{Answered, Event, Question, Verdict};
use exact_module_schema::local::clipboard::{CHANGES, READ_TEXT, WRITE_HTML};
use serde_json::json;

/// The package's own app, which declares what this one calls.
macro_rules! declared {
    ($file:literal) => {
        include_str!(concat!(
            "../../../../../modules/packages/clipboard/tests/notes/",
            $file
        ))
    };
}

/// Notes, whose window copies a message, pastes, and follows what the clipboard holds.
fn source(copy: &str) -> String {
    let calls = format!(
        r#"  state follows = true
  resource kinds = clipboardKinds() when follows as shape ClipboardKinds
  mutation copied as shape string
  mutation pasted as shape ClipboardText
  action message:
    writeText(text="replaced by the HTML")
    send copied = {copy}
  action both:
    send copied = {copy}
    writeText(text="after the HTML")
  action leave:
    copyText("copied last")
    signOut()
  action paste:
    send pasted = readText()
  action enter:
    copyText("copied by Enter")
  action follow:
    follows = !follows
  action typeDraft(v: string):
    writeText(text="without a press")
    send pasted = readText()"#
    );
    let shown = r#"    column gap=8:
      button "Copy a message" press=message testId="copy"
      button "Copy both" press=both
      button "Copy and sign out" press=leave testId="leave"
      button "Paste" press=paste testId="paste"
      button `Follows ${follows}` press=follow testId="follow"
      button `Draft ${draft}`
      button (kinds.text ? "Holds text" : "Holds nothing")
      button (match copied { case some(html) => html, case none => "" })
      button (match pasted { case some(held) => held.text ?? "No text", case none => "" })
      button (failed(pasted) ? "Refused" : "")
"#;
    let notes = fixture::NOTES
        .replacen("input=typeDraft", "input=typeDraft submit=enter", 1)
        .replacen("  action typeDraft(v: string):", &calls, 1)
        .replacen("    column gap=8:\n", shown, 1);
    let calls = declared!("app.contract").lines().next().unwrap();
    let calls = calls.replacen("writeUrl, ", "", 1);
    let calls = match copy.starts_with("writeHtml") {
        true => calls,
        false => calls.replacen("writeHtml, ", "", 1),
    };
    format!("{calls}\n{notes}")
}

/// The app as `exact build linux` packs it.
fn packed(source: &str, app_ts: Option<(String, String)>) -> (fixture::Notebook, Answers, Sent) {
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../apps/notes/release/app.json")).unwrap();
    let clipboard: serde_json::Value = serde_json::from_str(declared!("app.json")).unwrap();
    for key in ["packages", "grants"] {
        manifest[key] = clipboard[key].clone();
    }
    let files = app_ts.as_ref().map(|(text, _)| ("app.ts", &**text));
    let mut fixture =
        fixture::notebook_with(source, &manifest.to_string(), files.as_slice()).unwrap();
    let root = fixture.data.path();
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported_for_target(&root.join("app.contract"), "linux").unwrap()
    else {
        panic!("expected a collection")
    };
    let module = app_ts.map(|(_, bundle)| {
        let compiled = exact_js_ibex_compile::compile_module("app.ts", &bundle);
        compiled.unwrap().bytes
    });
    let auth = fixture.config.auth.clone();
    let linked = Some([7; 32]);
    let (app, plan) =
        api::account::prepare(root, compiled.envelope, auth, false, module, linked, "").unwrap();
    assert_eq!(app.provider(&plan), api::Provider::Providers);
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::account::decode_with_plan::<false>(&bytes).unwrap();
    let account = api::account::get(&app).unwrap();
    fixture.config.envelope = account.envelope.clone();

    let (schema, grants) = clipboard_provider(root, &plan);
    let package = Package::clipboard_reader(&schema).unwrap();
    let target = exact_module_schema::Target::Linux;
    let mut services = Services::start(&plan, vec![package], grants, None, target).unwrap();
    let sent = Sent::connect(&mut services);
    let answers = Answers {
        script: account.module.clone().map(|module| (plan, module)),
        services: Some(services),
        ..Default::default()
    };
    (fixture, answers, sent)
}

/// Opens the app, which signs in to north, then to south.
fn opened(
    source: &str,
    app_ts: Option<(String, String)>,
    streams: &'static str,
    check: impl FnOnce(&Sender<Action>, &mut Pages, &Sent, &SharedStore<OAuthMemoryStore>),
) {
    let (fixture, answers, sent) = packed(source, app_ts);
    let accounts = Mutex::new(vec!["south", "north"]);
    let authorize: Authorize =
        Arc::new(move |step, _| granted(step, accounts.lock().unwrap().pop().unwrap()));
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let prepare = |channels: &mut worker::Channels| channels.streams = streams.into();
    let (input, mut pages, ended) =
        answering::<false>(&fixture, &store, authorize, false, prepare, answers);
    check(&input, &mut pages, &sent, &store);
    input.send(Action::End).unwrap();
    ended().unwrap();
}

/// Presses `button` on the page that shows it, and waits for `next`.
#[track_caller]
fn press(input: &Sender<Action>, pages: &mut Pages, shown: &mut Frame, button: &str, next: &str) {
    input
        .send(Action::Press(target(shown, button).unwrap()))
        .unwrap();
    show(input, pages, shown, next);
}

#[track_caller]
fn show(input: &Sender<Action>, pages: &mut Pages, shown: &mut Frame, next: &str) {
    if target(shown, next).is_none() {
        *shown = wait_for(input, pages, |f| target(f, next).is_some());
        input.send(Action::Presented(shown.receipt.id)).unwrap();
    }
}

fn first(input: &Sender<Action>, pages: &mut Pages) -> Frame {
    let shown = page(pages);
    input.send(Action::Presented(shown.receipt.id)).unwrap();
    shown
}

#[test]
fn an_account_uses_the_clipboard_and_a_read_ends_with_its_login() {
    opened(&source(MESSAGE), None, "", |input, pages, sent, _| {
        let holds = |text| json!({"text": text, "url": false, "html": false, "image": false});
        let mut shown = first(input, pages);
        let outside = sent.call(CHANGES);
        press(input, pages, &mut shown, "Sign in", "Profile north");
        assert!(!outside.live(), "the page before sign-in still follows");
        let mut follows = sent.call(CHANGES);
        let values = follows.sender().unwrap();
        let _ = values.send(holds(true));
        show(input, pages, &mut shown, "Holds text");

        input
            .send(Action::Press(target(&shown, "Copy a message").unwrap()))
            .unwrap();
        assert_eq!(sent.text(), "replaced by the HTML");
        sent.call(WRITE_HTML).finish(Ok(json!("<b>Tea</b>")));
        show(input, pages, &mut shown, "<b>Tea</b>");

        let field = target(&shown, "New note").unwrap();
        input.send(Action::Edit(field, 1, "Tea".into())).unwrap();
        show(input, pages, &mut shown, "Refused");
        assert!(sent.none());

        input.send(Action::Editor(field, 1, true, None)).unwrap();
        input.send(Action::Submit(field, 1)).unwrap();
        assert_eq!(sent.text(), "copied by Enter");

        input
            .send(Action::Press(target(&shown, "Paste").unwrap()))
            .unwrap();
        let late = sent.call(READ_TEXT);
        press(input, pages, &mut shown, "Sign out", "Sign in");
        assert!(!late.live() && !follows.live());
        late.finish(Ok(json!({"text": "of north"})));
        let _ = values.send(holds(true));
        sent.call(CHANGES);
        press(input, pages, &mut shown, "Sign in", "Profile south");
        sent.call(CHANGES);
        assert!(target(&shown, "of north").is_none());
        assert!(target(&shown, "Holds nothing").is_some());

        input
            .send(Action::Press(target(&shown, "Paste").unwrap()))
            .unwrap();
        sent.call(READ_TEXT).finish(Ok(json!({"text": "of south"})));
        show(input, pages, &mut shown, "of south");
    });
}

#[test]
fn app_ts_copies_for_each_login() {
    opened(
        &source(r#"share("Tea")"#),
        Some(share()),
        "",
        |input, pages, sent, _| {
            let mut shown = first(input, pages);
            for account in ["Profile north", "Profile south"] {
                press(input, pages, &mut shown, "Sign in", account);
                // The page before sign-in and the account's page follow the clipboard.
                sent.call(CHANGES);
                sent.call(CHANGES);
                input
                    .send(Action::Press(target(&shown, "Copy a message").unwrap()))
                    .unwrap();
                assert_eq!(sent.text(), "replaced by the HTML");
                let request = sent.call(WRITE_HTML);
                assert_eq!(request.arguments["html"], "<b>Tea</b>");
                request.finish(Ok(json!("<b>Tea</b>")));
                show(input, pages, &mut shown, "<b>Tea</b>");
                press(input, pages, &mut shown, "Sign out", "Sign in");
            }
        },
    );
}

const MESSAGE: &str = r#"writeHtml(html="<b>Tea</b>", text="*Tea*")"#;

#[test]
fn presses_use_the_clipboard_in_order_once_the_store_is_free() {
    opened(&source(MESSAGE), None, "", |input, pages, sent, store| {
        let mut shown = first(input, pages);
        press(input, pages, &mut shown, "Sign in", "Profile north");
        sent.call(CHANGES);
        sent.call(CHANGES);
        let held = store.lease().unwrap();
        for button in ["Paste", "Copy both"] {
            let button = target(&shown, button).unwrap();
            input.send(Action::Press(button)).unwrap();
        }
        // The window has answered both presses once it shows this one.
        press(input, pages, &mut shown, "Follows true", "Follows false");
        assert!(sent.none());
        drop(held);
        sent.call(READ_TEXT).finish(Ok(json!({"text": "Milk"})));
        sent.call(WRITE_HTML);
        assert_eq!(sent.text(), "after the HTML");
        show(input, pages, &mut shown, "Milk");
    });
}

#[test]
fn a_login_that_ends_while_the_store_is_busy_copies_nothing() {
    opened(&source(MESSAGE), None, "", |input, pages, sent, store| {
        let mut shown = first(input, pages);
        press(input, pages, &mut shown, "Sign in", "Profile north");
        sent.call(CHANGES);
        sent.call(CHANGES);
        let held = store.lease().unwrap();
        let copy = target(&shown, "Copy a message").unwrap();
        input.send(Action::Press(copy)).unwrap();
        press(input, pages, &mut shown, "Follows true", "Follows false");
        store.backend().set_locked(true);
        drop(held);
        // The page outside asks for the kinds as it opens.
        sent.call(CHANGES);
        wait_for(input, pages, |f| target(f, "Sign in").is_some());
        assert!(sent.none());
    });
}

#[test]
fn an_action_that_signs_out_copies_its_text() {
    opened(&source(MESSAGE), None, "", |input, pages, sent, store| {
        let mut shown = first(input, pages);
        sent.call(CHANGES);
        press(input, pages, &mut shown, "Sign in", "Profile north");
        sent.call(CHANGES);
        press(input, pages, &mut shown, "Copy and sign out", "Sign in");
        assert_eq!(sent.text(), "copied last");
        sent.call(CHANGES);

        // The sign-out waits for the store with the texts before it.
        press(input, pages, &mut shown, "Sign in", "Profile south");
        sent.call(CHANGES);
        let held = store.lease().unwrap();
        for button in ["Copy a message", "Copy and sign out"] {
            let button = target(&shown, button).unwrap();
            input.send(Action::Press(button)).unwrap();
        }
        press(input, pages, &mut shown, "Follows true", "Follows false");
        assert!(sent.none());
        drop(held);
        assert_eq!(sent.text(), "replaced by the HTML");
        assert_eq!(sent.text(), "copied last");
        show(input, pages, &mut shown, "Sign in");
    });
}

/// The login can end between a press and the read of the store that would answer its sign-out.
#[test]
fn only_a_sign_out_of_the_app_lets_its_text_outlive_the_login() {
    let (fixture, answers, sent) = packed(&source(MESSAGE), None);
    let transport = ServiceTransport::new(&fixture.config.auth);
    let store = SharedStore::new(OAuthMemoryStore::new());
    let window = WindowState {
        size: (540, 480),
        facts: WindowFacts::default(),
        hours: None,
    };
    let opener = opener(
        crate::desktop::screen::tests::facts::font(),
        Rc::new(Cell::new(window)),
        #[cfg(feature = "event-streams")]
        String::new(),
    );
    let (woken, wakes) = mpsc::channel();
    let wake = Arc::new(move || {
        let _ = woken.send(());
    });
    let mut door = AccountDoor::open(fixture.config, &store, opener, wake).unwrap();
    let mut inside = |door: &mut AccountDoor<_>| {
        while door.phase() != Phase::Inside {
            let steps = door.take_outbound().sign_in;
            let waits = steps.is_empty();
            for step in steps {
                match step.exchange_with(&transport) {
                    Some(answer) => door.exchanged(step.ticket(), answer),
                    None => door.proved(step.ticket(), north(step.step())),
                };
            }
            if waits && door.phase() != Phase::Inside {
                wakes.recv_timeout(Duration::from_secs(8)).unwrap();
            }
        }
    };
    let (input, _events) = mpsc::channel();
    let mut linked = linked::Linked::new(answers.services.unwrap(), input);
    // The page offers a sign-in once the door has told it that nobody is signed in.
    let _ = door.take_outbound();
    ask(&mut door, "sign-in");
    inside(&mut door);

    for own in [false, true] {
        linked.dispatch(&mut door, Vec::new(), Vec::new(), false);
        let made = ask(&mut door, "leave");
        linked.press(&mut door, made);
        if !own {
            store.backend().set_locked(true);
        }
        let _ = door.take_outbound();
        assert_ne!(door.phase(), Phase::Inside);
        linked.dispatch(&mut door, Vec::new(), Vec::new(), false);
        if own {
            assert_eq!(sent.text(), "copied last");
        }
        assert!(sent.none());
        if !own {
            store.backend().set_locked(false);
            inside(&mut door);
        }
    }
}

/// Presses the button `id`. Returns the tickets of the calls that the press made.
fn ask(door: &mut AccountDoor<OAuthMemoryStore>, id: &str) -> std::ops::Range<Ticket> {
    let engine = door.engine().unwrap();
    let from = engine.engine().next_ticket();
    let test_id = id.into();
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id }) else {
        panic!("no button {id}")
    };
    engine.post(Event::Press { node });
    while engine.run() != Verdict::Idle {}
    from..engine.engine().next_ticket()
}

/// The door withholds the calls while another process holds the store, so they leave with those of
/// a later press.
#[test]
fn the_door_withholds_a_read_that_no_press_made_and_a_cancelled_call() {
    let (fixture, answers, sent) = packed(&source(MESSAGE), None);
    let store = SharedStore::new(OAuthMemoryStore::new());
    let window = WindowState {
        size: (540, 480),
        facts: WindowFacts::default(),
        hours: None,
    };
    let opener = opener(
        crate::desktop::screen::tests::facts::font(),
        Rc::new(Cell::new(window)),
        #[cfg(feature = "event-streams")]
        String::new(),
    );
    let mut door = AccountDoor::open(fixture.config, &store, opener, Arc::new(|| {})).unwrap();
    let (input, _events) = mpsc::channel();
    let mut linked = linked::Linked::new(answers.services.unwrap(), input);
    let mut release = |door: &mut AccountDoor<_>, copied: Option<std::ops::Range<Ticket>>| {
        if let Some(copied) = copied {
            linked.press(door, copied);
        }
        let calls = door.take_outbound().calls;
        let withheld = door.contended();
        let cancelled = door.engine().unwrap().take_cancelled();
        linked.dispatch(door, calls, cancelled, withheld);
    };
    let held = store.lease().unwrap();
    // It ends the kinds that the page has asked for.
    ask(&mut door, "follow");
    ask(&mut door, "paste");
    release(&mut door, None);
    assert!(sent.none());
    drop(held);
    let copied = ask(&mut door, "copy");
    release(&mut door, Some(copied));
    assert_eq!(sent.text(), "replaced by the HTML");
    sent.call(WRITE_HTML);
    assert!(sent.none());
}

/// The streams of an account learn of ended calls too.
#[cfg(feature = "event-streams")]
#[test]
fn an_account_with_an_event_stream_ends_the_calls_that_its_page_left() {
    let rows = "profile home - - 60000 0 0";
    opened(&source(MESSAGE), None, rows, |input, pages, sent, _| {
        let mut shown = first(input, pages);
        let follows = sent.call(CHANGES);
        press(input, pages, &mut shown, "Follows true", "Follows false");
        // The window answers this press after it has ended the calls of the last one.
        press(input, pages, &mut shown, "Follows false", "Follows true");
        sent.call(CHANGES);
        assert!(!follows.live());
    });
}

#[test]
fn an_installed_app_with_other_features_asks_to_be_reinstalled() {
    use sha2::{Digest, Sha256};
    let fixture = fixture::notebook(fixture::NOTES).unwrap();
    let (root, auth) = (fixture.data.path(), &fixture.config.auth);
    let envelope = fixture.config.envelope.clone();
    let (app, plan) =
        api::account::prepare(root, envelope, auth.clone(), false, None, None, "").unwrap();
    let installed = api::encode(&app, &plan).unwrap();
    product::signs_in_alike(&installed, &app.id, auth, api::account::decode).unwrap();
    // This stands for the record of a build whose features this one lacks.
    let field = b"\n{\"auth\":";
    let at = installed.windows(field.len()).position(|w| w == field);
    let mut body = installed[32..].to_vec();
    let at = at.unwrap() - 32 + 2;
    body.splice(at..at, *b"\"later\":1,");
    let installed = [Sha256::digest(&body).to_vec(), body].concat();
    let refused =
        product::signs_in_alike(&installed, &app.id, auth, api::account::decode).unwrap_err();
    assert!(refused.starts_with("Rebuild and reinstall"), "{refused}");
}
