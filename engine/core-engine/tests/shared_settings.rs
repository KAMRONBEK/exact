//! A persisted root state saved by one window reaches the app's other windows
//! without a reopen (`LLP 1172.009` E7).

use exact_core_engine::{CoreEngine, ExactApp, HostInputs};
use exact_core_plan::{RootSettings, StyleColumn as Column};
use exact_engine_api::{
    Answered, Cause, Engine, Event, Metrics, Question, Reply, StyledPlatform, Verdict, Viewport,
};
use exact_plan::{Plan, SlotsId, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct FixedPlatform;
impl StyledPlatform for FixedPlatform {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let chars: usize = r.runs.iter().map(|run| run.text.chars().count()).sum();
        Metrics::new(chars as f32 * 8.0, 19.0, 13.0)
    }
}

/// What a platform store can hold for one key.
#[derive(Clone, Debug, PartialEq)]
enum Kept {
    Text(String),
    Number(f64),
    /// Bytes the slot's decoder refuses.
    Undecodable,
}

#[derive(Default)]
struct Store {
    kept: Mutex<BTreeMap<String, Kept>>,
    saves: AtomicUsize,
}

impl Store {
    fn get(&self, name: &str) -> Option<Kept> {
        self.kept.lock().unwrap().get(name).cloned()
    }

    fn put(&self, name: &str, kept: Option<Kept>) {
        let mut all = self.kept.lock().unwrap();
        match kept {
            Some(kept) => all.insert(name.into(), kept),
            None => all.remove(name),
        };
    }

    fn text(&self, name: &str) -> String {
        match self.get(name) {
            Some(Kept::Text(text)) => text,
            other => panic!("{name} holds {other:?}"),
        }
    }
}

impl RootSettings for Store {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        let name = plan.str(plan.slot(id).name);
        match self.get(name)? {
            Kept::Text(text) => Some(Value::str(&text)),
            Kept::Number(n) => Some(Value::Number(n)),
            Kept::Undecodable => None,
        }
    }

    fn save(&self, plan: &Plan, id: SlotsId, value: &Value) {
        self.saves.fetch_add(1, Ordering::SeqCst);
        let kept = match value {
            Value::Number(n) => Kept::Number(*n),
            text => Kept::Text(text.as_str().expect("a string or number slot").into()),
        };
        let name = plan.str(plan.slot(id).name);
        self.put(name, Some(kept));
    }

    fn forget(&self, plan: &Plan, id: SlotsId, _: &Value) {
        let name = plan.str(plan.slot(id).name);
        self.put(name, None);
    }
}

const APP: &str = r#"component App
  state draft = "" persist
  state count = 0 persist
  state local = ""
  derive shout = `${draft}!`
  action addA
    draft = draft + "A"
  action addB
    draft = draft + "B"
  action clear
    draft = ""
  action more
    count = count + 1
  action note
    local = local + "x"
  view
    column
      text `Saved [${draft}] ${shout} ${count} ${local}` testId="saved"
      button "A" testId="a" press=addA
      button "B" testId="b" press=addB
      button "Clear" testId="clear" press=clear
      button "More" testId="more" press=more
      button "Note" testId="note" press=note
"#;

struct Window {
    engine: CoreEngine,
    wakes: Arc<AtomicUsize>,
}

impl Window {
    fn open(app: &Arc<ExactApp>, store: &Arc<Store>, id: u64) -> Self {
        let host = HostInputs {
            viewport: Viewport {
                width: 400.0,
                height: 600.0,
                font: 16.0,
            },
            platform: Box::new(FixedPlatform),
            column: Column::Web,
        };
        let mut engine = CoreEngine::new(app.plan(), id, host).expect("engine");
        engine.set_root_settings(store.clone());
        let wakes = Arc::new(AtomicUsize::new(0));
        let woken = wakes.clone();
        engine.attach_app(app.clone(), id == 1, move || {
            woken.fetch_add(1, Ordering::SeqCst);
        });
        engine.open("/").expect("open");
        Self { engine, wakes }
    }

    fn node(&mut self, test_id: &str) -> u32 {
        let test_id = test_id.into();
        match self.engine.sync(Question::Find { test_id }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("no node: {other:?}"),
        }
    }

    fn press(&mut self, test_id: &str) {
        let node = self.node(test_id);
        assert_eq!(self.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    /// What the host does when the app wakes it: drain, then read the scene.
    fn wake(&mut self) {
        self.engine.take_window_intents();
    }

    /// Whether a host that draws only what changed draws on this wake.
    fn draws(&mut self) -> bool {
        let fenced = self.engine.sync_auth_fence();
        self.engine.take_adopted_settings() || fenced
    }

    fn saved(&mut self) -> String {
        self.text("saved")
    }

    fn text(&mut self, test_id: &str) -> String {
        let node = self.node(test_id);
        match self.engine.sync(Question::Text { node }) {
            Ok(Answered::Texts(texts)) => texts.concat(),
            other => panic!("no text: {other:?}"),
        }
    }
}

fn app() -> Arc<ExactApp> {
    let plan = contract::compile(APP).expect("compiles");
    ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"))
}

#[test]
fn a_save_in_one_window_reaches_the_other_before_its_next_write() {
    let (app, store) = (app(), Arc::new(Store::default()));
    let mut main = Window::open(&app, &store, 1);
    main.press("a");
    let mut editor = Window::open(&app, &store, 2);
    assert_eq!(editor.saved(), "Saved [A] A! 0 ");
    assert_eq!(main.wakes.load(Ordering::SeqCst), 0);

    editor.press("b");
    assert_eq!(store.text("draft"), "AB");
    assert_eq!(main.wakes.load(Ordering::SeqCst), 1);
    assert_eq!(editor.wakes.load(Ordering::SeqCst), 0);
    let turns = main.engine.turns(0).len();
    let saves = store.saves.load(Ordering::SeqCst);
    main.wake();
    // The reader and the derived value follow, in one recorded turn that saves nothing.
    assert_eq!(main.saved(), "Saved [AB] AB! 0 ");
    assert_eq!(store.saves.load(Ordering::SeqCst), saves);
    assert_eq!(editor.wakes.load(Ordering::SeqCst), 0);
    let new = main.engine.turns(turns as u64);
    assert_eq!(new.len(), 1);
    assert!(matches!(new[0].cause, Cause::Open(_)));
    assert_eq!(new[0].verdict, Verdict::Accepted);
    assert_eq!(new[0].writes.len(), 1);
    assert_eq!(new[0].writes[0].slot, "draft");
    // A second drain has nothing left to adopt.
    main.wake();
    assert_eq!(main.engine.turns(turns as u64).len(), 1);

    // The next write builds on the adopted value. Posting it also syncs, with no wake.
    main.press("a");
    assert_eq!(store.text("draft"), "ABA");
    editor.press("b");
    assert_eq!(store.text("draft"), "ABAB");
    main.wake();
    assert_eq!(main.saved(), "Saved [ABAB] ABAB! 0 ");
}

#[test]
fn a_wake_reports_each_adopted_save_once_also_after_an_input_took_it() {
    let (app, store) = (app(), Arc::new(Store::default()));
    let mut writer = Window::open(&app, &store, 1);
    let mut reader = Window::open(&app, &store, 2);
    assert!(!reader.draws());

    writer.press("a");
    assert!(reader.draws());
    assert!(!reader.draws());
    assert!(!writer.draws());

    // The reader's own turn takes the save before the wake arrives.
    writer.press("b");
    reader.press("note");
    assert_eq!(reader.saved(), "Saved [AB] AB! 0 x");
    assert!(reader.draws());

    // The store did not keep this save, so the reader has nothing new.
    writer.press("a");
    store.put("draft", None);
    assert!(!reader.draws());
}

#[test]
fn windows_converge_on_the_last_save_and_keep_what_the_store_cannot_give() {
    let (app, store) = (app(), Arc::new(Store::default()));
    let mut one = Window::open(&app, &store, 1);
    let mut two = Window::open(&app, &store, 2);
    let mut three = Window::open(&app, &store, 3);

    // Both presses are posted before either runs. A run reads the other
    // window's save first, so neither write is lost.
    let a = one.node("a");
    let b = two.node("b");
    assert_eq!(one.engine.post(Event::Press { node: a }), Verdict::Queued);
    assert_eq!(two.engine.post(Event::Press { node: b }), Verdict::Queued);
    assert_eq!(one.engine.run(), Verdict::Accepted);
    assert_eq!(two.engine.run(), Verdict::Accepted);
    assert_eq!(store.text("draft"), "AB");
    for window in [&mut one, &mut two, &mut three] {
        window.wake();
        assert_eq!(window.saved(), "Saved [AB] AB! 0 ");
    }

    // Unsaved state stays in its window, and another slot's save leaves it alone.
    one.press("note");
    two.press("more");
    assert_eq!(store.get("count"), Some(Kept::Number(1.)));
    one.wake();
    three.wake();
    assert_eq!(one.saved(), "Saved [AB] AB! 1 x");
    assert_eq!(three.saved(), "Saved [AB] AB! 1 ");

    // An empty value is a value.
    three.press("clear");
    one.wake();
    assert_eq!(one.saved(), "Saved [] ! 1 x");

    // A removed, undecodable or mistyped stored value leaves the reader's value alone.
    two.wake();
    for kept in [None, Some(Kept::Undecodable), Some(Kept::Number(7.))] {
        two.press("a");
        one.wake();
        let before = store.text("draft");
        two.press("a");
        store.put("draft", kept);
        let turns = one.engine.turns(0).len();
        one.wake();
        assert_eq!(one.saved(), format!("Saved [{before}] {before}! 1 x"));
        assert_eq!(one.engine.turns(0).len(), turns);
        // The reader's next write replaces what the store held.
        one.press("b");
        two.wake();
        assert_eq!(two.saved(), format!("Saved [{before}B] {before}B! 1 "));
    }
}

#[test]
fn a_forgotten_value_is_the_initial_one_in_every_window_and_stays_out_of_the_store() {
    let source = APP.replace("    draft = \"\"\n", "    forget draft\n");
    let app = ExactApp::new(contract::compile(&source).unwrap());
    let store = Arc::new(Store::default());
    let mut one = Window::open(&app, &store, 1);
    let mut two = Window::open(&app, &store, 2);
    one.press("a");
    two.wake();
    assert_eq!(two.saved(), "Saved [A] A! 0 ");

    one.press("clear");
    assert_eq!(one.saved(), "Saved [] ! 0 ");
    let saves = store.saves.load(Ordering::SeqCst);
    two.wake();
    assert_eq!(two.saved(), "Saved [] ! 0 ");
    // Later turns of either window keep it out, until one leaves another value.
    one.press("note");
    two.press("note");
    assert_eq!(store.saves.load(Ordering::SeqCst), saves);
    assert_eq!(store.get("draft"), None);
    two.press("b");
    one.wake();
    assert_eq!(one.saved(), "Saved [B] B! 0 x");
    assert_eq!(store.text("draft"), "B");
}

/// A store in the root keeps its state under the name that readers use.
#[test]
fn a_store_gets_its_persisted_state_back() {
    let plan = contract::compile(
        r#"store Desk:
  state draft = "" persist
  action write(value: string):
    draft = value
component App:
  store desk = Desk()
  view:
    column:
      text desk.draft testId="saved"
      button "Write" testId="write" press=desk.write("no salt")
"#,
    )
    .unwrap();
    let store = Arc::new(Store::default());
    let open = || Window::open(&ExactApp::new(plan.clone()), &store, 1);
    let mut first = open();
    assert_eq!(first.saved(), "");
    first.press("write");
    assert_eq!(store.text("desk.draft"), "no salt");
    drop(first);
    assert_eq!(open().saved(), "no salt");
}

#[test]
fn a_refused_turn_keeps_the_local_draft_until_the_next_save() {
    let plan = contract::compile(
        r#"component App
  state draft = "" persist
  state delayMs = 1
  state runs = 0
  action append
    draft = draft + "A"
  action toggle
    delayMs = 4294967297 - delayMs
  action count
    runs = runs + 1
  task preview when draft != "" key=draft
    after(delayMs, count)
  view
    column
      text `[${draft}] ${runs}` testId="saved"
      button "Append" testId="append" press=append
      button "Toggle" testId="toggle" press=toggle
"#,
    )
    .unwrap();
    let app = ExactApp::new(plan);
    let store = Arc::new(Store::default());
    let mut writer = Window::open(&app, &store, 1);
    let mut reader = Window::open(&app, &store, 2);

    // Only the reader has an invalid delay when the draft first arms its task.
    reader.press("toggle");
    writer.press("append");
    let start = reader.engine.turns(0).len() as u64;
    reader.wake();
    reader.wake();
    let turns = reader.engine.turns(start);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].verdict, Verdict::CommitRefused);
    assert!(turns[0].writes.is_empty());
    assert_eq!(reader.saved(), "[] 0");
    assert_eq!(store.text("draft"), "A");

    reader.press("toggle");
    assert_eq!(reader.saved(), "[] 0");
    writer.press("append");
    reader.wake();
    assert_eq!(reader.saved(), "[AA] 0");
    let clock = Event::Clock { by_ms: Some(2.) };
    assert_eq!(reader.engine.post(clock), Verdict::Queued);
    assert_eq!(reader.engine.run(), Verdict::Accepted);
    assert_eq!(reader.saved(), "[AA] 1");
    assert_eq!(store.saves.load(Ordering::SeqCst), 2);
}

#[test]
fn separate_apps_and_closed_windows_receive_no_wakes() {
    let store = Arc::new(Store::default());
    let (first, second) = (app(), app());
    let mut one = Window::open(&first, &store, 1);
    let mut other = Window::open(&second, &store, 1);
    one.press("a");
    assert_eq!(other.wakes.load(Ordering::SeqCst), 0);
    other.wake();
    assert_eq!(other.saved(), "Saved [] ! 0 ");

    // A window that closed is not woken, and its registration is gone.
    let closed = Window::open(&first, &store, 2);
    let wakes = closed.wakes.clone();
    drop(closed);
    one.press("a");
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert_eq!(first.window_count(), 1);
}

const LANGUAGES: &str = r#"component App
  state first = t("title")
  state divisor = 1
  derive title = t("title")
  derive quotient = 1 / divisor
  action german
    setLocale("de-AT")
  action table
    setLocale("de")
  action french
    setLocale("fr-CH")
  action system
    setLocale("")
  action refused
    setLocale("en")
    divisor = 0
  view
    column
      text `${first} / ${title}` testId="saved"
      text quotient.toString()
      button "German" testId="german" press=german
      button "Table" testId="table" press=table
      button "French" testId="french" press=french
      button "System" testId="system" press=system
      button "Refused" testId="refused" press=refused
"#;

fn languages(tables: &[(&str, &str)]) -> Arc<ExactApp> {
    translated(LANGUAGES, tables)
}

fn translated(source: &str, tables: &[(&str, &str)]) -> Arc<ExactApp> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("strings")).unwrap();
    for (tag, title) in tables {
        let table = format!(r#"{{"title":"{title}"}}"#);
        std::fs::write(dir.path().join(format!("strings/{tag}.json")), table).unwrap();
    }
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let plan = contract::compile_path(&path).expect("compiles");
    ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"))
}

#[test]
fn a_chosen_language_is_kept_and_reaches_the_other_windows() {
    let app = languages(&[("en", "Hello"), ("de", "Hallo")]);
    let store = Arc::new(Store::default());
    let mut one = Window::open(&app, &store, 1);
    let mut two = Window::open(&app, &store, 2);
    assert_eq!(one.saved(), "Hello / Hello");

    one.press("german");
    assert_eq!(one.saved(), "Hello / Hallo");
    // The tag stays as written, and the other window follows without a save of its own.
    assert_eq!(store.text("#locale"), "de-AT");
    two.wake();
    assert_eq!(two.saved(), "Hello / Hallo");
    // Choosing it again changes nothing, so nothing is saved.
    two.press("german");
    assert_eq!(store.saves.load(Ordering::SeqCst), 1);

    // A refused turn keeps the earlier choice.
    let node = one.node("refused");
    one.engine.post(Event::Press { node });
    assert_ne!(one.engine.run(), Verdict::Accepted);
    assert_eq!(one.saved(), "Hello / Hallo");
    assert_eq!(store.text("#locale"), "de-AT");

    // The next launch reads the choice before its first initializer.
    let mut next = Window::open(&app, &store, 3);
    assert_eq!(next.saved(), "Hallo / Hallo");
    // It outranks a change of the system language until the app forgets it.
    next.engine
        .update_host_facts(|facts| facts.locale = "en-GB".into());
    assert_eq!(next.saved(), "Hallo / Hallo");
    next.press("system");
    assert_eq!(next.saved(), "Hallo / Hello");
    two.wake();
    assert_eq!(two.saved(), "Hello / Hello");
    let mut last = Window::open(&app, &store, 4);
    assert_eq!(last.saved(), "Hello / Hello");
}

#[test]
fn a_choice_of_the_system_language_holds_in_every_window_when_the_system_changes() {
    let app = languages(&[("en", "Hello"), ("de", "Hallo")]);
    let store = Arc::new(Store::default());
    let mut windows = [1, 2].map(|id| Window::open(&app, &store, id));
    for (language, press, shown) in [
        ("de", "table", "Hello / Hallo"),
        ("en", "system", "Hello / Hallo"),
        ("en", "system", "Hello / Hello"),
    ] {
        for window in &mut windows {
            window
                .engine
                .update_host_facts(|facts| facts.locale = language.into());
            assert_eq!(window.saved(), shown);
        }
        windows[0].press(press);
        windows[1].wake();
    }
    assert_eq!(store.saves.load(Ordering::SeqCst), 2);
}

#[test]
fn a_release_without_the_picker_follows_the_system_language() {
    let tables = [("en", "Hello"), ("de", "Hallo")];
    let store = Arc::new(Store::default());
    Window::open(&languages(&tables), &store, 1).press("german");
    let source = "component App\n  view\n    text t(\"title\") testId=\"saved\"\n";
    let app = translated(source, &tables);
    assert_eq!(Window::open(&app, &store, 1).saved(), "Hello");
    assert_eq!(store.text("#locale"), "de-AT");
}

#[test]
fn a_kept_language_applies_once_a_release_brings_its_table() {
    let store = Arc::new(Store::default());
    let app = languages(&[("en", "Hello"), ("de", "Hallo")]);
    Window::open(&app, &store, 1).press("french");
    assert_eq!(store.text("#locale"), "fr-CH");
    assert_eq!(Window::open(&app, &store, 2).saved(), "Hello / Hello");
    let app = languages(&[("en", "Hello"), ("de", "Hallo"), ("fr", "Bonjour")]);
    assert_eq!(Window::open(&app, &store, 1).saved(), "Bonjour / Bonjour");
    // A value that is no language tag leaves the system language.
    for kept in [
        None,
        Some(Kept::Undecodable),
        Some(Kept::Text("fr_".into())),
    ] {
        store.put("#locale", kept);
        assert_eq!(Window::open(&app, &store, 1).saved(), "Hello / Hello");
    }
}

/// A signed-in app. The screen of `home` is for signed-in people if it has a `guard`, and with
/// `enters` a sign-in calls `reset` too.
fn signed_in(guard: &str, enters: &str) -> Arc<ExactApp> {
    let source = r#"routes nav:
  tab home "/"GUARD
  tab login "/login"
source list(token: string) -> string:
  url "https://rows.example/list"
  header "Authorization" "Bearer {token}"
component App:
  state token = "" persist
  resource rows = list(token) when token != ""
  action enter(who: string):
    token = who
    nav = ENTERS(nav, "/")
  action leave:
    token = ""
    nav = reset(nav, "/login")
  view:
    column:
      button "Ann" press=enter("ann") testId="ann"
      button "Bo" press=enter("bo") testId="bo"
      button "Leave" press=leave testId="leave"
      text `${top(nav).name} ${token}: ${rows}` testId="saved"
"#;
    let source = source.replace("GUARD", guard).replace("ENTERS", enters);
    ExactApp::new(contract::compile(&source).unwrap())
}

fn answer(window: &mut Window, body: &str) {
    for ask in window.engine.take_work() {
        let reply = Reply::Response {
            status: 200,
            headers: vec![],
            body: body.into(),
        };
        window.engine.deliver(&ask.capability, reply);
    }
}

/// The second window is asleep while the first one signs a person out and the next one in, so it
/// finds only the second token in the store.
#[test]
fn a_window_that_slept_through_a_sign_out_drops_the_first_persons_rows() {
    let guard = "\n    when token != \"\" else redirect login";
    for (guard, enters) in [("", "go"), ("", "reset"), (guard, "go"), (guard, "reset")] {
        let (app, store) = (signed_in(guard, enters), Arc::new(Store::default()));
        let mut first = Window::open(&app, &store, 1);
        first.press("ann");
        let mut second = Window::open(&app, &store, 2);
        answer(&mut second, r#""Oak""#);
        assert_eq!(second.saved(), "home ann: Oak");

        first.press("leave");
        first.press("bo");
        answer(&mut first, r#""Fir""#);
        second.wake();
        let shown = second.saved();
        assert!(shown.ends_with(" bo: "), "{guard} {enters}: {shown}");
        let asked = second.engine.take_work();
        assert_eq!(asked[0].headers[0].1, "Bearer bo");
        assert_eq!(store.text("token"), "bo");
        // Nothing that the second window does on the way moves the next person.
        first.wake();
        assert_eq!(first.saved(), "home bo: Fir", "{guard} {enters}");
    }
}

/// A reset mounts the guarded screen again in the sleeping window, before or after the window
/// reads the next token. The screen asks for its rows with the next token only.
#[test]
fn a_sleeping_windows_screen_asks_nothing_for_the_person_who_left() {
    let source = r#"routes nav:
  home "/" Home:
    when token != "" else redirect login
  login "/login" Login
source list(token: string) -> string:
  url "https://rows.example/list"
  header "Authorization" "Bearer {token}"
component App:
  state token = "" persist
  action enter(who: string):
    token = who
    nav = reset(nav, "/")
  action leave:
    token = ""
    nav = reset(nav, "/login")
  provide:
    token = token
  view:
    column:
      button "Ann" press=enter("ann") testId="ann"
      button "Bo" press=enter("bo") testId="bo"
      button "Leave" press=leave testId="leave"
      outlet
component Home:
  inject:
    token: string
  resource rows = list(token) when token != ""
  view:
    text `${token}: ${rows}` testId="saved"
component Login:
  view:
    text "signed out" testId="saved"
"#;
    let asked = |window: &mut Window| -> Vec<String> {
        let work = window.engine.take_work();
        work.into_iter().map(|w| w.headers[0].1.clone()).collect()
    };
    for (press, shown, asks) in [
        ("bo", "bo: ", &["Bearer bo"][..]),
        ("leave", "signed out", &[]),
    ] {
        let app = ExactApp::new(contract::compile(source).unwrap());
        let store = Arc::new(Store::default());
        let mut first = Window::open(&app, &store, 1);
        first.press("ann");
        let mut second = Window::open(&app, &store, 2);
        assert_eq!(asked(&mut second), ["Bearer ann"]);

        first.press(press);
        second.wake();
        assert_eq!(second.saved(), shown);
        assert_eq!(asked(&mut second), asks);
    }
}

/// The server knows the person by a cookie, so no saved state changes with the person.
#[test]
fn a_reset_in_one_window_drops_the_rows_of_every_kind_of_resource_in_the_other() {
    let source = r#"routes nav:
  tab home "/"
  tab login "/login"
source list(part: string) -> string:
  url "https://rows.example/{part}"
component App:
  state seen = "" persist
  resource plain = list("plain")
  resource each = list(part) for part in ["a", "b"] key=part
  resource paged = list(cursor ?? "paged")
    pages cursor: string
    next p => none
    limit 2
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Leave" press=leave testId="leave"
      text `${plain}|${each.join(",")}|${paged.join(",")} ${current(plain)}` testId="saved"
"#;
    let app = ExactApp::new(contract::compile(source).unwrap());
    let store = Arc::new(Store::default());
    let mut first = Window::open(&app, &store, 1);
    let mut second = Window::open(&app, &store, 2);
    answer(&mut second, r#""Oak""#);
    assert_eq!(second.saved(), "Oak|Oak,Oak|Oak true");

    first.press("leave");
    assert!(second.draws());
    assert_eq!(second.saved(), "|,| false");
    answer(&mut second, r#""Fir""#);
    assert_eq!(second.saved(), "Fir|Fir,Fir|Fir true");
    // It hears of each `reset` once.
    assert!(!second.draws());
    assert!(second.engine.take_work().is_empty());
}

/// Ann's answers are on the screen, and Bo's are on their way.
#[test]
fn a_reset_clears_every_kind_of_answer_in_its_own_window() {
    let source = r#"routes nav:
  tab home "/"GUARD
  tab login "/login"
source list(token: string, part: string) -> string:
  url "https://rows.example/{part}"
  header "Authorization" "Bearer {token}"
source person() -> string:
  url "https://rows.example/person"
component App:
  state token = "ann"
  resource who = person()
  resource own = list(token, "own")
  resource cookie = list("", "cookie")
  resource each = list("", part) for part in ["a", "b"] key=part
  resource paged = list("", cursor ?? "paged")
    pages cursor: string
    next p => none
    limit 2
  action enter:
    token = "bo"
    nav = reset(nav, "/login")
  action go:
    nav = go(nav, "/login")
  action search:
    token = "ann, page 2"
  view:
    column:
      button "Bo" press=enter testId="bo"
      button "Go" press=go testId="go"
      button "Search" press=search testId="search"
      text `${who}|${own}|${cookie}|${each.join(",")}|${paged.join(",")}` testId="saved"
      text `${current(own)} ${pending(own)} ${current(cookie)} ${pending(cookie)} ${pending(each)} ${pending(paged)}` testId="flags"
"#;
    for guard in ["", "\n    when who != \"\" else redirect login"] {
        let app = ExactApp::new(contract::compile(&source.replace("GUARD", guard)).unwrap());
        let mut window = Window::open(&app, &Arc::new(Store::default()), 1);
        answer(&mut window, r#""Oak""#);
        let oak = "Oak|Oak|Oak|Oak,Oak|Oak";
        assert_eq!(window.saved(), oak);
        // Inside one account the last answer stays until the next one.
        window.press("go");
        assert!(window.engine.take_work().is_empty());
        window.press("search");
        assert_eq!(window.saved(), oak);
        assert_eq!(window.engine.take_work().len(), 1);

        window.press("bo");
        assert_eq!(window.saved(), "|||,|", "{guard}");
        assert_eq!(window.text("flags"), "false true false true true true");
        let asked = window.engine.take_work();
        assert_eq!(asked.len(), 6, "{guard}");
        for ask in asked {
            let reply = Reply::Response {
                status: 200,
                headers: vec![],
                body: r#""Fir""#.into(),
            };
            window.engine.deliver(&ask.capability, reply);
        }
        assert_eq!(window.saved(), "Fir|Fir|Fir|Fir,Fir|Fir", "{guard}");
        assert_eq!(window.text("flags"), "true false true false false false");
        assert!(window.engine.take_work().is_empty());
    }
}
