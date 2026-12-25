//! What a guarded page shows while its guard waits, and which visits a refusal leaves (LLP 1212.001 D1, D2).

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn as Column;
use exact_engine_api::{
    Acknowledgement, Answered, Engine, Event, Metrics, Question, Reply, StyledPlatform, Verdict,
    Viewport,
};
use exact_plan::Plan;

struct FixedPlatform;
impl StyledPlatform for FixedPlatform {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(10., 10., 8.)
    }
}

fn opened(source: &str, url: &str) -> CoreEngine {
    let plan = contract::compile(source).expect("the app compiles");
    let plan = Plan::decode(&plan.encode()).unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        platform: Box::new(FixedPlatform),
        column: Column::Web,
    };
    let mut engine = CoreEngine::new(&plan, 1, host).unwrap();
    engine.open(url).unwrap();
    engine
}

fn find(engine: &mut CoreEngine, id: &str) -> Option<u32> {
    while let Some(revision) = engine.take_revision().unwrap() {
        let header = revision.header;
        let shown = Acknowledgement::new(header.session, header.revision, header.generation);
        assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
    }
    let test_id = id.into();
    match engine.sync(Question::Find { test_id }).unwrap() {
        Answered::Node(node) => node,
        other => panic!("{other:?}"),
    }
}

fn press(engine: &mut CoreEngine, id: &str) {
    let node = find(engine, id).unwrap();
    engine.post(Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
}

const SESSION: &str = r#"
type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://notes.example/session"
routes nav pending=Waiting:
  tab home "/"
  tab private "/private"
    when session.signedIn else redirect login
    detail "/detail"
  login "/login"
component App:
  resource session = getSession() as shape Session else empty()
  view:
    column navigationKey=`${top(nav).id}`:
      text top(nav).name testId="page"
component Waiting:
  view:
    text "Waiting" testId="waiting"
"#;

#[test]
fn a_view_without_an_outlet_waits_for_the_guard_of_its_page() {
    let mut engine = opened(SESSION, "/detail");
    assert_eq!(find(&mut engine, "page"), None);
    assert!(find(&mut engine, "waiting").is_some());
    let session = engine.take_work().remove(0).capability;
    let answer = Reply::Response {
        status: 200,
        headers: vec![],
        body: br#"{"signedIn":true}"#.to_vec(),
    };
    assert_eq!(engine.deliver(&session, answer), Verdict::Accepted);
    assert!(find(&mut engine, "page").is_some());
    assert_eq!(find(&mut engine, "waiting"), None);
    assert_eq!(engine.url(), "/detail");
}

#[test]
fn a_view_without_an_outlet_shows_a_page_while_another_tab_waits() {
    for url in ["/", "/login"] {
        let mut engine = opened(SESSION, url);
        assert!(find(&mut engine, "page").is_some());
        assert_eq!(find(&mut engine, "waiting"), None);
    }
}

#[test]
fn a_refused_page_that_is_not_open_has_no_view_and_no_request() {
    let tab = r#"tab home "/" Login
  tab account "/account" Account:
    when allowed else redirect login
  login "/login" Login"#;
    let around = r#"tab home "/" Login
  area "/area" Area:
    when allowed else redirect login
    tab account "/area/account" Account
  login "/login" Login"#;
    let first = r#"account "/" Account
    when allowed else redirect login
  login "/login" modal Login"#;
    for (routes, url) in [
        (tab, "/"),
        (tab, "/account"),
        (around, "/"),
        (first, "/"),
        (first, "/login"),
    ] {
        let source = format!(
            r#"
type Profile = {{
  name: string,
}}
source getProfile() -> Profile:
  url "https://notes.example/profile"
routes nav:
  {routes}
component App:
  state allowed = false
  action enter:
    allowed = true
  action leave:
    allowed = false
  view:
    column:
      button "Enter" press=enter testId="enter"
      button "Leave" press=leave testId="leave"
      outlet
component Login:
  view:
    text "Login"
component Area:
  view:
    text "Area"
component Account:
  resource profile = getProfile() as shape Profile
  view:
    column:
      text "Account" testId="account"
      if profile.name == "Ada":
        text "Ada" testId="answer"
"#
        );
        let mut engine = opened(&source, url);
        assert_eq!(find(&mut engine, "account"), None, "{routes} at {url}");
        assert_eq!(engine.take_work().len(), 0, "{routes} at {url}");
        // Each time the guard allows the page again, the page asks again.
        for _ in 0..2 {
            press(&mut engine, "enter");
            assert!(find(&mut engine, "account").is_some(), "{routes} at {url}");
            assert_eq!(find(&mut engine, "answer"), None, "{routes} at {url}");
            let mut work = engine.take_work();
            assert_eq!(work.len(), 1, "{routes} at {url}");
            let answer = Reply::Response {
                status: 200,
                headers: vec![],
                body: br#"{"name":"Ada"}"#.to_vec(),
            };
            let profile = work.remove(0).capability;
            assert_eq!(engine.deliver(&profile, answer), Verdict::Accepted);
            assert!(find(&mut engine, "answer").is_some(), "{routes} at {url}");
            press(&mut engine, "leave");
            assert_eq!(find(&mut engine, "account"), None, "{routes} at {url}");
        }
    }
}

#[test]
fn a_covered_page_is_asked_for_its_own_address() {
    // A derive has one value for all visits, that of the open page.
    let page = "top(nav).params.id != hidden";
    for (guard, derives, asked) in [
        (page.to_owned(), String::new(), true),
        (
            "known".to_owned(),
            format!("  derive known = {page}\n"),
            false,
        ),
    ] {
        let source = format!(
            r#"
routes nav:
  home "/" Home
  note "/note/:id" Note:
    when {guard} else redirect home
  help "/help" Help
component App:
  state hidden = "0"
{derives}  action follow(url: string):
    nav = push(nav, url)
  action hide(id: string):
    hidden = id
  view:
    column:
      button "Note" press=follow("/note/7") testId="open"
      button "Help" press=follow("/help") testId="cover"
      button "Hide" press=hide("7") testId="hide"
      outlet
component Home:
  view:
    text "Home"
component Note(id: string):
  view:
    text id testId="note"
component Help:
  view:
    text "Help" testId="help"
"#
        );
        let mut engine = opened(&source, "/");
        press(&mut engine, "open");
        let note = find(&mut engine, "note");
        assert!(note.is_some(), "{guard}");
        press(&mut engine, "cover");
        assert!(find(&mut engine, "help").is_some(), "{guard}");
        assert_eq!(find(&mut engine, "note"), note, "{guard}");
        press(&mut engine, "hide");
        assert_eq!(find(&mut engine, "note").is_none(), asked, "{guard}");
        assert!(find(&mut engine, "help").is_some(), "{guard}");
    }
}

/// `outer` guards the page around the tab `account`, and `inner` that tab. `outlet` stands in `view`.
fn closed_tab(outer: &str, inner: &str, view: &str) -> CoreEngine {
    let source = format!(
        r#"
routes nav:
  tab home "/" Login
  area "/area" Login:
    when {outer} else redirect login
    tab account "/area/account" Account:
      when {inner} else redirect login
  login "/login" Login
component App:
  state allowed = false
  state count = -1
  view:
    column:
{view}
component Login:
  view:
    text "Login" testId="login"
component Account:
  view:
    text "Account" testId="account"
"#
    );
    opened(&source, "/")
}

#[test]
fn each_guard_that_the_view_can_ask_keeps_a_refused_page_away() {
    let outlet = "      outlet";
    // A name that a component around the outlet binds is another one.
    let wrapped = r#"      Frame():
        outlet
component Frame:
  slot
  view:
    match some("text"):
      some(allowed):
        children
      none:
        text "None""#;
    for (outer, inner, view) in [
        ("allowed", "depth(nav) > 0", outlet),
        ("depth(nav) > 0", "allowed", outlet),
        ("allowed", "allowed", wrapped),
    ] {
        let mut engine = closed_tab(outer, inner, view);
        assert_eq!(find(&mut engine, "account"), None, "{outer}, {inner}");
        assert!(find(&mut engine, "login").is_some(), "{outer}, {inner}");
    }
}

#[test]
fn a_view_does_not_ask_a_guard_that_it_cannot_answer_for() {
    let bound = r#"      match some("text"):
        some(allowed):
          outlet
        none:
          text "None""#;
    for (guard, view) in [
        ("range(count).length > 0", "      outlet"),
        ("allowed", bound),
    ] {
        let mut engine = closed_tab(guard, guard, view);
        assert!(find(&mut engine, "login").is_some(), "{guard}");
    }
}

#[test]
fn a_name_of_the_app_that_a_guard_would_read_differently_in_a_page_still_compiles() {
    let own_top = "fn top(r: Router) -> number = stack(r).length\n";
    for (own, param) in [("", "allowed"), (own_top, "name")] {
        let source = format!(
            r#"
{own}type Profile = {{
  name: string,
}}
source getProfile() -> Profile:
  url "https://notes.example/profile"
routes nav:
  home "/" Home
  account "/account" Account:
    when allowed else redirect home
component App:
  state allowed = true
  view:
    column navigationKey="app":
      outlet
component Home:
  view:
    text "Home"
component Account:
  resource profile = getProfile() as shape Profile
  state saved = ""
  action save({param}: string):
    saved = `${{profile.name}} ${{{param}}}`
  view:
    column:
      button "Save" press=save("now") testId="save"
      if saved == " now":
        text "Saved" testId="saved"
"#
        );
        let mut engine = opened(&source, "/account");
        press(&mut engine, "save");
        assert!(find(&mut engine, "saved").is_some(), "{param}");
    }
}

fn visits(routes: &str) -> CoreEngine {
    let source = format!(
        r#"
routes nav:
{routes}  list "/list"
  login "/login"
    ?next: string = ""
component App:
  state allowed = false
  state count = 0
  action more:
    count = count + 1
  action list:
    nav = push(nav, "/list")
  action private:
    nav = push(nav, "/private")
  action leave:
    nav = back(nav)
  view:
    column navigationKey=`${{top(nav).id}}`:
      text `${{allowed}} ${{count}}`
      button "More" press=more testId="more"
      button "List" press=list testId="list"
      button "Private" press=private testId="private"
      button "Back" press=leave testId="back"
"#
    );
    opened(&source, "/")
}

#[test]
fn back_from_a_refused_visit_shows_the_page_under_it() {
    let mut engine = visits(
        r#"  home "/"
  private "/private"
    when allowed else redirect login
"#,
    );
    press(&mut engine, "list");
    press(&mut engine, "private");
    assert_eq!(engine.url(), "/login?next=%2Fprivate");
    press(&mut engine, "back");
    assert_eq!(engine.url(), "/list");
}

#[test]
fn the_page_that_a_guard_names_opens_once() {
    for routes in [
        r#"  home "/"
    when allowed else redirect login
  private "/private"
"#,
        r#"  tab home "/"
  tab private "/private"
    when allowed else redirect login
"#,
    ] {
        let mut engine = visits(routes);
        let router = |engine: &CoreEngine| format!("{:?}", engine.slot_by_name("nav"));
        assert_eq!(engine.url(), "/login?next=%2F");
        let opened = router(&engine);
        press(&mut engine, "more");
        assert_eq!(router(&engine), opened);
    }
}
