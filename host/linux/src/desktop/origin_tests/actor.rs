//! The client of `dataActor` beside a device-local collection (LLP 1192 D1).
use super::*;
use crate::data_actor::tests::{module, TALK, TOOK_V1};
use crate::event_streams::socket::tests::{accept, listen};

#[path = "deadlines.rs"]
mod deadlines;

const GOODBYE: (u8, &[u8]) = (8, b"\x03\xe8");

const APP: &str = r#"routes nav:
  home "/"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component App:
  state draft = ""
  resource line = live() as shape string else empty()
  mutation told as shape string
  mutation passed as shape string then after
  mutation other as shape string
  action edit(v: string):
    draft = v
  action add:
    write added = notes.add(Note(title=draft))
  action ask:
    send told = reply()
  action both:
    send passed = hold()
  action after:
    send other = plain()
  action leave:
    write left = notes.add(Note(title=draft))
    nav = reset(nav, path("home"))
  view:
    column:
      input value=draft input=edit aria-label="Title"
      button "Add" press=add
      button "Ask" press=ask
      button "Both" press=both
      button "Leave" press=leave
      text `line ${line}.`
      text (other ?? "none")
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#;

fn open(
    root: &std::path::Path,
    module: &[u8],
) -> (
    Sender<Action>,
    Pages,
    std::thread::JoinHandle<Result<(), String>>,
) {
    let path = root.join("app.contract");
    let compiled = contract::CompileSession::new().compile_path_ported_for_target(&path, "linux");
    let Ok(contract::PortCompiled::Collection(compiled)) = compiled else {
        panic!(
            "{}",
            compiled
                .err()
                .map_or_else(String::new, |e| contract::format_compile_errors(&e))
        );
    };
    let described = api::origin::describe_script(root, compiled.envelope, true, module.to_vec());
    let (app, plan) = described.unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    api::origin::decode_sending(&bytes).unwrap_err();
    let (mut app, envelope) = api::origin::decode_actor(&bytes).unwrap();
    let calls = script::actor::connect(&mut app).map(|open| open as script::Connect);
    start(root, app, envelope, LaunchUrl::default(), calls)
}

#[test]
fn seeded_a_client_and_saved_rows_share_a_window_until_a_reset_or_its_end() {
    let (server, address) = listen();
    let grants = [format!("net.websocket ws://{address}")];
    let script = TALK.replace("ADDRESS", &address)
        + r#"
let count = 0; it.hold = () => "passed"; it.plain = () => `plain ${++count}`;"#;
    let module = module(&script, &grants, &[]);
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).unwrap();
    write("app.contract", APP);
    write("app.ts", "export {};");
    write(
        "app.json",
        r#"{"app":{"id":"org.example.talk","name":"Talk"},"dataActor":{"scope":"session-reset","sources":["live","reply","hold"]}}"#,
    );

    let (input, mut pages, handle) = open(root.path(), &module);
    let send = |action| input.send(action).unwrap();
    let show = |pages: &mut Pages, names: &[&str]| {
        let all = |f: &Frame| names.iter().all(|name| target(f, name).is_some());
        let frame = wait_for(&input, pages, all);
        send(Action::Presented(frame.receipt.id));
        frame
    };
    let first = show(&mut pages, &["Ask", "Add"]);
    send(Action::Press(target(&first, "Ask").unwrap()));
    let mut old = accept(&server);
    old.accept(TOOK_V1);
    show(&mut pages, &["line open v1|."]);
    // The server speaks while the collection saves a row.
    send(Action::Edit(
        target(&first, "Title").unwrap(),
        1,
        "Oak".into(),
    ));
    send(Action::Press(target(&first, "Add").unwrap()));
    old.send(0x81, b"hi");
    assert_eq!(old.receive(), (1, b"hi".into()));
    let both = show(&mut pages, &["line open v1|hi|.", "Oak"]);
    // The answer of the client starts a call that the plain worker takes.
    send(Action::Press(target(&both, "Both").unwrap()));
    let both = show(&mut pages, &["plain 1", "line open v1|hi|."]);

    // One action writes a row and resets the page.
    send(Action::Edit(
        target(&both, "Title").unwrap(),
        2,
        "Elm".into(),
    ));
    send(Action::Press(target(&both, "Leave").unwrap()));
    let fresh = show(&mut pages, &["line .", "Oak", "Elm"]);
    assert_eq!(old.receive(), (GOODBYE.0, GOODBYE.1.into()));
    old.ends();
    send(Action::Press(target(&fresh, "Ask").unwrap()));
    let mut new = accept(&server);
    new.accept(TOOK_V1);
    // The page reads again, from the new client only.
    let again = show(&mut pages, &["line open v1|."]);
    send(Action::Edit(
        target(&again, "Title").unwrap(),
        3,
        "Ash".into(),
    ));
    send(Action::Press(target(&again, "Add").unwrap()));
    send(Action::End);
    handle.join().unwrap().unwrap();
    assert_eq!(new.receive(), (GOODBYE.0, GOODBYE.1.into()));
    new.ends();

    // The write that was under way at the end has lasted.
    let (input, mut pages, handle) = open(root.path(), &module);
    let rows = |f: &Frame| ["Oak", "Elm", "Ash"].iter().all(|n| target(f, n).is_some());
    wait_for(&input, &mut pages, rows);
    input.send(Action::End).unwrap();
    handle.join().unwrap().unwrap();
}
