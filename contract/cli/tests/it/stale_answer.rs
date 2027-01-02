//! `lower-stale-answer`: a resource that still reads the answer for its earlier
//! arguments, where an action, a field or another request takes it for the new one.

const ID: &str = "lower-stale-answer";

/// The lines and messages of this warning alone.
fn stale(source: &str) -> Vec<(u32, String)> {
    let (result, warnings) = contract::compile_warned(source);
    result.unwrap_or_else(|e| panic!("{e}\n{source}"));
    (warnings.into_iter())
        .filter(|w| w.id == ID)
        .map(|w| (w.span.line, w.message))
        .collect()
}

/// Notes by id, with `lines` in the component before its view and `view` in it.
fn notes(lines: &str, view: &str) -> String {
    let indented =
        |text: &str, by: &str| -> String { text.lines().map(|l| format!("{by}{l}\n")).collect() };
    format!(
        r#"type Note = {{ id: string, title: string, owner: string }}
source oneNote(id: string) -> Note:
  url "https://notes.example/notes/{{id}}"
source person(id: string) -> string:
  url "https://notes.example/people/{{id}}"
source rename(id: string, title: string) -> Note:
  url "https://notes.example/notes/{{id}}"
  method "PATCH"
  body json
component Notes:
  state openId = ""
  state draft = ""
  resource note = oneNote(openId) when openId != ""
  mutation saved as shape Note
  action open(id: string):
    openId = id
  action edit(text: string):
    draft = text
{}  view:
    column:
      button "Open" press=open("a")
{}"#,
        indented(lines, "  "),
        indented(view, "      "),
    )
}

const SAVE: &str = "action save:\n  send saved = rename(openId, note.title)";
const PRESS: &str = "button \"Save\" press=save";

#[test]
fn an_action_a_field_and_a_request_that_take_the_earlier_answer_are_named() {
    let found = |lines: &str, view: &str| {
        let mut found = stale(&notes(lines, view));
        assert_eq!(found.len(), 1, "{lines}\n{view}\n{found:?}");
        found.remove(0).1
    };
    let start = "when `openId` changes, `note` still reads the answer for the earlier `openId` until the new one arrives, and for good if that request fails. ";
    for (lines, view, said) in [
        (SAVE, PRESS, "`save` then sends the earlier answer: put this under `if current(note):`"),
        // Through a derive, a `let` and a component's prop.
        (
            "derive title = note.title.trim()\naction save:\n  let now = title\n  send saved = rename(openId, now)",
            PRESS,
            "`save` then sends the earlier answer (through `now`): put this under `if current(note):`",
        ),
        // A test of the draft is no test of the answer.
        (
            "state draftOf = \"\"\nderive title = draftOf == openId ? draft : note.title\naction save:\n  send saved = rename(openId, title)",
            PRESS,
            "`save` then sends the earlier answer (through `title`): put this under `if current(note):`",
        ),
        (
            "",
            "input value=note.title input=edit aria-label=\"Title\"",
            "This field then offers the earlier answer for editing: make it `readonly` while `current(note)` is false",
        ),
        (
            "derive busy = pending(saved)",
            "input value=note.title input=edit readonly=busy aria-label=\"Title\"",
            "This field then offers the earlier answer for editing: make it `readonly` while `current(note)` is false",
        ),
        // `!pending` alone lets the answer back in once the request has failed.
        (
            "resource owner = person(note.owner) when !pending(note)",
            "text owner",
            "`owner` is then asked with the earlier answer: add `current(note)` to its `when`",
        ),
        (
            "resource owner = person(note.owner)",
            "text owner",
            "`owner` is then asked with the earlier answer: add `current(note)` to its `when`",
        ),
        // A task that runs once acts on whatever answer is there.
        (
            "state adopted = false\naction adopt:\n  adopted = true\n  draft = note.title\ntask begin when openId != \"\" && !adopted:\n  after(10, adopt)",
            "text draft",
            "`adopt` then writes the earlier answer: add `current(note)` to the `when` of `task begin`",
        ),
        // The worst use is the one named.
        (
            &format!("{SAVE}\nresource owner = person(note.owner)"),
            &format!("{PRESS}\ninput value=note.title input=edit aria-label=\"Title\"\ntext owner"),
            "`save` then sends the earlier answer: put this under `if current(note):`",
        ),
    ] {
        assert_eq!(found(lines, view), format!("{start}{said}"));
    }
}

#[test]
fn a_field_in_a_row_component_that_edits_under_the_new_question_is_named() {
    let source = r#"type Line = { n: number, text: string }
source linesOf(doc: string, scope: string) -> Line[]:
  url "https://desk.example/{scope}/{doc}"
type Draft = { doc: string, n: number, text: string }
component Desk:
  state doc = ""
  state scope = "a"
  state drafts: Draft[20] = []
  resource lines = linesOf(doc, scope)
  derive mine = drafts.filter(d => d.doc == doc)
  action open(id: string):
    doc = id
  action edit(n: number, text: string):
    drafts = drafts.filter(d => d.n != n).concat([Draft(doc=doc, n=n, text=text)]).slice(-20)
  view:
    column:
      button "Open" press=open("a")
      for l in lines key=l.n:
        Sentence(line=l, draft=mine.find(d => d.n == l.n), edit=edit)
component Sentence(line: Line, draft: Draft?, edit: action(number, string)):
  derive text = draft?.text ?? line.text
  view:
    textarea value=text input=edit(line.n) aria-label="Translation"
"#;
    let found = stale(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].1.ends_with(
            "This field then offers the earlier answer (through `l`) for editing: make it `readonly` while `current(lines)` is false"
        ),
        "{found:?}"
    );
    // The field edits the row it shows when nothing in it says `doc`.
    let own = source.replace("Draft(doc=doc,", "Draft(doc=\"\",");
    assert_eq!(stale(&own), []);
}

#[test]
fn a_tested_answer_and_one_that_only_shows_are_quiet() {
    let field = "input value=title input=edit aria-label=\"Title\"";
    for (lines, view) in [
        ("", "text note.title"),
        ("action save:\n  if current(note):\n    send saved = rename(openId, note.title)", PRESS),
        ("action save:\n  if note is Ok:\n    send saved = rename(openId, note.title)", PRESS),
        (
            "action save:\n  match note:\n    case Ok(n):\n      send saved = rename(openId, n.title)\n    case _:\n      draft = \"\"",
            PRESS,
        ),
        (
            "derive ready = !pending(note) && !failed(note)\naction save:\n  if ready:\n    send saved = rename(openId, note.title)",
            PRESS,
        ),
        (
            "derive loaded = note.id == openId\naction save:\n  let go = loaded && draft == \"\"\n  if go:\n    send saved = rename(openId, note.title)",
            PRESS,
        ),
        // The control tests it, or is only there while it holds.
        (SAVE, "button \"Save\" press=save disabled=(!current(note))"),
        (SAVE, "if current(note):\n  button \"Save\" press=save"),
        ("derive title = current(note) ? note.title : \"\"", field),
        ("derive title = note.title", "if current(note):\n  input value=title input=edit aria-label=\"Title\""),
        ("derive title = note.title\nderive ready = current(note)", &format!("{field} readonly=(!ready)")),
        ("resource owner = person(note.owner) when current(note)", "text owner"),
        // Only when to ask depends on the answer, not what to ask.
        ("resource owner = person(openId) when note.owner != \"\"", "text owner"),
        // The answer goes out under its own identity.
        ("action save:\n  send saved = rename(note.id, note.title)", PRESS),
        // The key runs the task again for the new answer.
        (
            "action adopt:\n  draft = note.title\ntask begin key=note.id:\n  after(10, adopt)",
            "text draft",
        ),
    ] {
        assert_eq!(stale(&notes(lines, view)), [], "{lines}\n{view}");
    }
}

#[test]
fn an_answer_whose_question_never_changes_is_quiet() {
    let source = notes(SAVE, PRESS);
    assert_eq!(stale(&source).len(), 1);
    // Nothing assigns the argument.
    assert_eq!(
        stale(&source.replace("    openId = id", "    draft = id")),
        []
    );
    // Only a timer moves it, as for a poll.
    let polled = source
        .replace("    openId = id", "    draft = id")
        .replace("oneNote(openId)", "oneNote(`${tick}`)")
        .replace(
            "  state draft = \"\"\n",
            "  state draft = \"\"\n  state tick = 0\n  action count:\n    tick = tick + 1\n  task poll mount:\n    every(1000, count)\n",
        );
    assert_eq!(stale(&polled), []);
    // Context after `with` does not identify the answer.
    let context = source.replace("oneNote(openId)", "oneNote(\"a\") with openId");
    let context = context.replace(
        "source oneNote(id: string)",
        "source oneNote(id: string, seen: string)",
    );
    assert_eq!(stale(&context), []);
}

#[test]
fn an_answer_that_a_sign_out_drops_is_quiet() {
    let source = r#"type Session = { token: string }
source login(code: string) -> Session:
  url "https://desk.example/login"
  method "POST"
  body json
source person(token: string) -> string:
  url "https://desk.example/me"
  header "Authorization" "Bearer {token}"
source greet(token: string, name: string) -> string:
  url "https://desk.example/hello"
  method "POST"
  header "Authorization" "Bearer {token}"
  body json
component Desk:
  state token = ""
  state code = ""
  resource me = person(token) when token != ""
  mutation signedIn as shape Session then keep
  mutation greeted as shape string
  action type(text: string):
    code = text
  action signIn:
    send signedIn = login(code)
  action keep:
    match signedIn:
      case some(s):
        token = s.token
      case none:
        token = ""
  action signOut:
    token = ""
  action hello:
    send greeted = greet(token, me)
  task begin when me != "":
    after(10, hello)
  view:
    column:
      input value=code input=type aria-label="Code"
      button "Sign in" press=signIn
      button "Sign out" press=signOut
"#;
    assert_eq!(stale(source), []);
}

/// `children` stand in two arms, and only the first is under a test of the answer. The checks
/// read a view that can share nodes among arms if a component such as `Panel` keeps its body.
#[test]
fn a_request_in_an_arm_without_the_test_is_named() {
    let found = ["!wide", "got + want == \"ab\""].map(|other| {
        let panels: String = (0..8).map(|i| format!("Panel(a=\"p{i}\")\n")).collect();
        let source = notes(
            "state wide = true\naction turn:\n  wide = !wide",
            &format!(
                "button \"Turn\" press=turn\n{panels}Frame(got=note.id, want=openId, wide=wide):\n  Owner(id=note.owner)"
            ),
        ) + &format!(
            r#"component Frame(got: string, want: string, wide: bool):
  slot
  view:
    if wide:
      if got == want:
        row:
          children
    elif {other}:
      column:
        children
component Owner(id: string):
  resource name = person(id)
  view:
    text name
component Panel(a: string):
  state open = false
  action flip:
    open = !open
  view:
    column:
      button press=flip:
        text a
      if open:
        text "one"
        text "two"
        text a
      text "three"
      text "four"
"#
        );
        let found = stale(&source).into_iter();
        let asks = found.filter(|(_, message)| message.contains("`name` is then asked"));
        asks.count()
    });
    assert_eq!(found, [1, 1]);
}
