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
