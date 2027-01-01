use super::*;
use exact_engine_api::{Deadlines, FailureKind, Reply};

const SEARCH: &str = r#"
routes nav:
  search "/" ?q: string = "" Search

source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

component App:
  view:
    main:
      outlet

component Search:
  props:
    q: string
    visitId: string
  state query = q
  state enabled = true
  derive term = query
  derive active = enabled
  derive ready = active && term != ""
  resource hits = lookup(term) when ready as shape string
  action another:
    nav = push(nav, path("search", q="second"))
  action toggle:
    enabled = !enabled
  view:
    column:
      input bind=query aria-label="Search" testId=`input-${visitId}`
      text query testId=`draft-${visitId}`
      text hits testId=`hits-${visitId}`
      button "Push" press=another testId=`push-${visitId}`
      button "Toggle" press=toggle testId=`toggle-${visitId}`
"#;

#[test]
fn arguments_and_gates_resolve_to_the_owning_slots() {
    let source = SEARCH
        .replace("state query = q", "state seed = q\n  state query = seed")
        .replace(
            "derive term = query",
            "derive draft = query\n  derive term = draft",
        );
    let plan = contract::compile(&source).unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    let inputs: Vec<_> = plan
        .visit_inputs
        .iter()
        .map(|row| {
            let slot = plan.slot(row.slot);
            assert!(slot.owner.is_some());
            assert_eq!(row.resource.0, 0);
            (
                plan.str(slot.name).split('#').next().unwrap(),
                row.initial_only,
            )
        })
        .collect();
    assert_eq!(
        inputs,
        [("seed", true), ("query", false), ("enabled", false)]
    );
    let literal = source.replace("lookup(term) when ready", "lookup(\"notes\")");
    let literal = contract::compile(&literal).unwrap();
    assert!(literal.visit_inputs.is_empty());
    assert!(!exact_core_link::emit(&literal)
        .unwrap()
        .contains(".with_visit_inputs()"));
    assert!(exact_core_link::emit(&plan)
        .unwrap()
        .contains(".with_http_members().with_visit_inputs()"));
    let mut links = exact_core_link::DYNAMIC;
    links.data = Some(const { &exact_core_plan::READS.with_http_members() });
    assert!(links
        .admit(&plan)
        .unwrap()
        .missing
        .contains_key("resources.visit-inputs-unlinked"));

    let mut invalid = plan.clone();
    invalid.visit_inputs[0].slot = plan.router.unwrap();
    assert!(Plan::decode(&invalid.encode()).is_err());
    let mut invalid = plan.clone();
    invalid.visit_inputs.swap(0, 1);
    assert!(Plan::decode(&invalid.encode()).is_err());
}

#[test]
fn unavailable_inputs_name_the_binding_and_remedy() {
    let forward = SEARCH
        .replace(
            "action another:",
            "resource later = lookup(q) as shape string\n  action another:",
        )
        .replace("derive term = query", "derive term = later");
    let error = contract::compile(&forward).unwrap_err();
    assert_eq!(error.id, "syntax-child-request-state", "{error}");
    assert!(
        error.message.contains("declare `later` above `hits`"),
        "{error}"
    );
    let cycle = SEARCH.replace("state query = q", "state query = hits");
    let error = contract::compile(&cycle).unwrap_err();
    assert_eq!(error.id, "type-initializer-scope", "{error}");
    assert!(error.message.contains("hits") && error.message.contains("route parameter"));
}

#[test]
fn separate_route_arms_cannot_share_input_slots() {
    let (_, screen) = SEARCH.split_once("component Search:").unwrap();
    let source = SEARCH.replace(
        " Search\n",
        " Search\n  other \"/other\" ?q: string = \"\" Other\n",
    ) + "\ncomponent Other:"
        + screen;
    let mut plan = contract::compile(&source).unwrap();
    assert_eq!(plan.visit_inputs.len(), 4);
    let second = plan.visit_inputs[2].slot;
    assert_ne!(
        plan.slot(plan.visit_inputs[0].slot).owner,
        plan.slot(second).owner
    );
    plan.visit_inputs[1].slot = second;
    assert!(Plan::decode(&plan.encode()).is_err());
}

pub(super) fn present(engine: &mut CoreEngine) {
    if let Some(rev) = engine.take_revision().unwrap() {
        ack(engine, &rev);
    }
}

pub(super) fn post(engine: &mut CoreEngine, id: &str, text: Option<&str>) {
    dispatch(engine, id, text);
    present(engine);
}

fn dispatch(engine: &mut CoreEngine, id: &str, text: Option<&str>) {
    let Answered::Node(Some(node)) = engine.sync(Question::Find { test_id: id.into() }).unwrap()
    else {
        panic!("missing {id}")
    };
    let event = match text {
        Some(text) => Event::Text {
            node,
            text: text.into(),
        },
        None => Event::Press { node },
    };
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
}

fn lookup(engine: &mut CoreEngine, term: &str) -> exact_core_engine::Capability {
    let work = engine.take_work();
    assert_eq!(work.len(), 1, "{term}: {work:?}");
    let request = work.into_iter().next().unwrap();
    assert_eq!(
        request.url,
        format!("https://notes.example/search?q={term}")
    );
    request.capability
}

pub(super) fn reply(body: &str) -> Reply {
    Reply::Response {
        status: 200,
        headers: vec![],
        body: format!("\"{body}\"").into_bytes(),
    }
}

#[test]
fn the_first_request_reads_the_initial_draft() {
    let source = SEARCH
        .replace("state query = q", r#"state query = """#)
        .replace("lookup(term) when ready", "lookup(query)");
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    let initial = lookup(&mut engine, "");
    post(&mut engine, "input-0", Some("notes"));
    lookup(&mut engine, "notes");
    assert_eq!(engine.deliver(&initial, reply("Late")), Verdict::Cancelled);
}

#[test]
fn notes_search_edits_only_one_visit_and_back_keeps_its_answer() {
    edit_one_visit(SEARCH);
}

/// The guard puts the page in a condition of its own, inside its route's arm.
fn guarded() -> String {
    SEARCH
        .replace(
            " Search\n",
            " Search:\n    when signedIn else redirect login\n  login \"/login\" Login\n",
        )
        .replace("component App:", "component App:\n  state signedIn = true")
        .replace(
            "component Search:",
            "component Login:\n  view:\n    text \"Sign in\"\n\ncomponent Search:",
        )
}

#[test]
fn a_guarded_page_searches_with_its_own_draft() {
    edit_one_visit(&guarded());
}

/// Routes that open one screen share its view and its request, and each visit keeps its own draft.
/// The wrapper's slot asks for the state of the screen's request.
#[test]
fn routes_of_one_screen_keep_their_visits_apart() {
    let one = SEARCH
        .replace(
            "      text hits testId",
            "      Frame():\n        if pending(hits):\n          text \"Loading\" testId=`loading-${visitId}`\n      text hits testId",
        )
        + "\ncomponent Frame:\n  slot\n  view:\n    column:\n      children\n";
    let other = |i| format!("  other{i} \"/other{i}\" ?q: string = \"\" Search\n");
    let others: String = (0..20).map(other).collect();
    let several = one
        .replace(" Search\n", &format!(" Search\n{others}"))
        .replace(
            r#"path("search", q="second")"#,
            r#"path("other13", q="second")"#,
        );
    let sizes = [&one, &several].map(|source| {
        let plan = contract::compile(source).unwrap();
        (plan.nodes.len(), plan.slots.len(), plan.resources.len())
    });
    assert_eq!(sizes[0], sizes[1]);
    edit_one_visit(&several);

    // The home page is under the opened one.
    let mut engine = visit_engine(&several);
    engine.open("/other7?q=slow").unwrap();
    present(&mut engine);
    let slow = lookup(&mut engine, "slow");
    assert_text(&mut engine, "loading-1", "Loading");
    assert_eq!(engine.deliver(&slow, reply("Found")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "hits-1", "Found");
    assert_text(&mut engine, "hits-0", "");
    let loading = Question::Find {
        test_id: "loading-1".into(),
    };
    assert!(matches!(
        engine.sync(loading).unwrap(),
        Answered::Node(None)
    ));
}

/// [`SEARCH`] with the status of its request, inside the slot of another component.
fn status_screen() -> String {
    SEARCH
        .replace(
            "  action another:",
            "  derive label = failed(hits) ? `failed ${failure(hits)?.code ?? \"\"}` : pending(hits) ? \"loading\" : hits is Ok ? \"ready\" : \"idle\"\n  action again:\n    if failed(hits):\n      refresh hits\n  action everywhere:\n    refresh all hits\n  action another:",
        )
        .replace(
            "      text hits testId",
            "      Frame():\n        text label testId=`status-${visitId}`\n        text (match hits { case Ok(v) => \"ok \" + v, case Pending => \"wait\", case Failed(e) => e.code, case Idle => \"off\" }) testId=`match-${visitId}`\n        text (current(hits) ? \"current\" : \"stale\") testId=`current-${visitId}`\n      button \"Again\" press=again testId=`again-${visitId}`\n      button \"All\" press=everywhere testId=`all-${visitId}`\n      text hits testId",
        )
        + "\ncomponent Frame:\n  slot\n  view:\n    column:\n      children\n"
}

#[test]
fn an_app_links_the_status_of_visits_only_if_a_screen_reads_it() {
    use exact_plan::code_links::VISIT_STATUS;
    for (source, reads) in [(SEARCH, false), (status_screen().as_str(), true)] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(
            exact_core_link::archive_code(&plan).links(VISIT_STATUS),
            reads
        );
        let links = exact_core_link::emit(&plan).unwrap();
        assert_eq!(links.contains(VISIT_STATUS), reads);
    }
}

/// The first frame already tells that the request of the page is out, also through a derive.
#[test]
fn a_page_that_opens_with_a_request_starts_as_loading() {
    let mut engine = visit_engine(&status_screen());
    engine.open("/?q=first").unwrap();
    present(&mut engine);
    assert_text(&mut engine, "status-0", "loading");
    assert_text(&mut engine, "match-0", "wait");
    assert_text(&mut engine, "current-0", "stale");
    let first = lookup(&mut engine, "first");
    assert_eq!(engine.deliver(&first, reply("Notes")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "status-0", "ready");
    assert_text(&mut engine, "current-0", "current");
}

/// A screen reads the status of its own visit's request, whatever the other visits wait for.
/// The pages come from one route, or from two that share the view.
#[test]
fn a_visit_reads_only_the_status_of_its_own_request() {
    let status = status_screen();
    let alias = status
        .replace(
            " Search\n",
            " Search\n  other \"/other\" ?q: string = \"\" Search\n",
        )
        .replace(
            r#"path("search", q="second")"#,
            r#"path("other", q="second")"#,
        );
    let settled = |engine: &mut CoreEngine| {
        assert_text(engine, "status-0", "ready");
        assert_text(engine, "match-0", "ok Notes");
        assert_text(engine, "current-0", "current");
        assert_text(engine, "hits-0", "Notes");
        assert_text(engine, "draft-0", "first");
    };
    for source in [&status, &alias] {
        let mut engine = visit_engine(source);
        engine.open("/").unwrap();
        present(&mut engine);
        assert_text(&mut engine, "status-0", "idle");
        post(&mut engine, "input-0", Some("first"));
        assert_text(&mut engine, "status-0", "loading");
        let first = lookup(&mut engine, "first");
        assert_eq!(engine.deliver(&first, reply("Notes")), Verdict::Accepted);
        present(&mut engine);
        settled(&mut engine);

        post(&mut engine, "push-0", None);
        present(&mut engine);
        let second = lookup(&mut engine, "second");
        assert_text(&mut engine, "status-1", "loading");
        assert_text(&mut engine, "match-1", "wait");
        assert_text(&mut engine, "current-1", "stale");
        settled(&mut engine);

        let refused = || Reply::Failed {
            kind: FailureKind::Network,
            message: "offline".into(),
        };
        assert_eq!(engine.deliver(&second, refused()), Verdict::Accepted);
        present(&mut engine);
        assert_text(&mut engine, "match-1", "offline");
        assert_text(&mut engine, "status-1", "failed offline");
        settled(&mut engine);

        // `refresh` asks for the visit whose action runs it.
        post(&mut engine, "again-1", None);
        let second = lookup(&mut engine, "second");
        assert_text(&mut engine, "status-1", "loading");
        settled(&mut engine);
        assert_eq!(engine.deliver(&second, refused()), Verdict::Accepted);
        present(&mut engine);

        // `refresh all` asks for every visit, and each one waits for its own answer.
        let both = |engine: &mut CoreEngine| {
            let mut asked = engine.take_work();
            assert_eq!(asked.len(), 2, "{asked:?}");
            asked.sort_by(|a, b| a.url.cmp(&b.url));
            <[_; 2]>::try_from(asked)
                .unwrap()
                .map(|work| work.capability)
        };
        post(&mut engine, "all-1", None);
        let [first, _] = both(&mut engine);
        assert_text(&mut engine, "status-0", "loading");
        assert_eq!(engine.deliver(&first, refused()), Verdict::Accepted);
        present(&mut engine);
        assert_text(&mut engine, "status-0", "failed offline");
        assert_text(&mut engine, "current-0", "current");
        assert_text(&mut engine, "hits-0", "Notes");
        assert_text(&mut engine, "status-1", "loading");
        post(&mut engine, "all-0", None);
        let [first, retried] = both(&mut engine);
        assert_eq!(engine.deliver(&first, reply("Notes")), Verdict::Accepted);
        present(&mut engine);
        assert_text(&mut engine, "status-1", "loading");
        settled(&mut engine);
        assert_eq!(engine.post(Event::Back), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine);
        assert_eq!(engine.deliver(&retried, reply("Late")), Verdict::Cancelled);
        settled(&mut engine);
    }
}

/// A screen whose second request waits for the first one of the same visit. Its own actions ask
/// for one of them again.
const CHAIN: &str = r#"
routes nav:
  page "/" ?q: string = "first" Page

source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

source detail(id: string, note: string) -> string:
  url "https://notes.example/search?q={id}-{note}"

component App:
  view:
    main:
      outlet

component Page:
  props:
    q: string
    visitId: string
  resource found = lookup(q) as shape string
  derive ready = !pending(found)
  resource more = detail(found, failed(found) ? "lost" : "ok") when ready as shape string
  action again:
    refresh found
  action everywhere:
    refresh found
    refresh all found
  action repeat:
    retry found
  action another:
    nav = push(nav, path("page", q="second"))
  view:
    column:
      text more testId=`more-${visitId}`
      button "Again" press=again testId=`again-${visitId}`
      button "All" press=everywhere testId=`all-${visitId}`
      button "Retry" press=repeat testId=`retry-${visitId}`
      button "Push" press=another testId=`push-${visitId}`
"#;

#[test]
fn a_request_waits_for_an_earlier_one_of_its_own_visit() {
    let mut engine = visit_engine(CHAIN);
    engine.open("/").unwrap();
    present(&mut engine);
    let first = lookup(&mut engine, "first");
    post(&mut engine, "push-0", None);
    let second = lookup(&mut engine, "second");

    // The second page's answer starts only its own second request.
    assert_eq!(engine.deliver(&second, reply("B")), Verdict::Accepted);
    present(&mut engine);
    let more = lookup(&mut engine, "B-ok");
    assert_eq!(engine.deliver(&more, reply("B more")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "more-1", "B more");
    assert_text(&mut engine, "more-0", "");

    // The argument reads the failure of the same visit.
    let refused = || Reply::Failed {
        kind: FailureKind::Network,
        message: "offline".into(),
    };
    assert_eq!(engine.deliver(&first, refused()), Verdict::Accepted);
    present(&mut engine);
    let lost = lookup(&mut engine, "-lost");

    // Asking again for the first page closes the gate of its second request, and only there.
    post(&mut engine, "retry-1", None);
    assert!(engine.take_work().is_empty());
    post(&mut engine, "retry-0", None);
    let first = lookup(&mut engine, "first");
    assert_eq!(engine.deliver(&lost, reply("Late")), Verdict::Cancelled);
    assert_eq!(engine.deliver(&first, reply("A")), Verdict::Accepted);
    present(&mut engine);
    let more = lookup(&mut engine, "A-ok");
    assert_eq!(engine.deliver(&more, reply("A more")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "more-0", "A more");
    assert_text(&mut engine, "more-1", "B more");

    // One action that asks for its visit and for all of them asks once for each.
    post(&mut engine, "again-1", None);
    lookup(&mut engine, "second");
    post(&mut engine, "all-1", None);
    let asked = engine.take_work();
    let mut asked: Vec<_> = asked.iter().map(|work| work.url.as_str()).collect();
    asked.sort_unstable();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].ends_with("q=first") && asked[1].ends_with("q=second"));
}

/// A write can change what the other pages show, so they all ask again.
#[test]
fn a_write_of_a_screen_refreshes_every_visit() {
    let source = CHAIN
        .replace(
            "component App:",
            "source save() -> string:\n  method POST\n  url \"https://notes.example/save\"\n\ncomponent App:",
        )
        .replace(
            "  action again:\n    refresh found",
            "  mutation saved as shape string refreshes found\n  action again:\n    send saved = save()",
        );
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    post(&mut engine, "push-0", None);
    for work in engine.take_work() {
        let refused = Reply::Failed {
            kind: FailureKind::Network,
            message: "offline".into(),
        };
        assert_eq!(engine.deliver(&work.capability, refused), Verdict::Accepted);
        present(&mut engine);
    }
    engine.take_work();
    post(&mut engine, "again-1", None);
    let [save] = <[_; 1]>::try_from(engine.take_work()).unwrap();
    let saved = reply("Saved");
    assert_eq!(engine.deliver(&save.capability, saved), Verdict::Accepted);
    present(&mut engine);
    let asked = engine.take_work();
    let mut asked: Vec<_> = asked.iter().map(|work| work.url.as_str()).collect();
    asked.sort_unstable();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].ends_with("q=first") && asked[1].ends_with("q=second"));
}

/// A `with` value repeats a request, and another request of the screen can hold its answer. The
/// answer is current in both cases while the request is out.
#[test]
fn an_answer_stays_current_while_its_request_repeats() {
    let source = status_screen()
        .replace("lookup(term: string)", "lookup(term: string, token: string)")
        .replace("q={term}\"", "q={term}&t={token}\"")
        .replace("lookup(term) when", "lookup(term) with token when")
        .replace(
            "  action again:",
            "  state token = \"one\"\n  resource ahead = lookup(\"second\") with token as shape string\n  action sign:\n    token = \"two\"\n  action again:",
        )
        .replace(
            "      button \"Again\"",
            "      text ahead\n      button \"Sign\" press=sign testId=`sign-${visitId}`\n      button \"Again\"",
        );
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    let ahead = lookup(&mut engine, "second&t=one");
    assert_eq!(engine.deliver(&ahead, reply("Second")), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "input-0", Some("second"));
    assert_text(&mut engine, "hits-0", "Second");
    assert_text(&mut engine, "status-0", "loading");
    assert_text(&mut engine, "current-0", "current");
    let hits = lookup(&mut engine, "second&t=one");
    assert_eq!(engine.deliver(&hits, reply("Second")), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "sign-0", None);
    assert_text(&mut engine, "status-0", "loading");
    assert_text(&mut engine, "current-0", "current");
}

/// In an app every turn moves the clock, and a request then reads the inputs of all visits.
#[test]
fn a_guarded_page_asks_again_while_the_clock_moves() {
    for source in [SEARCH, &guarded()] {
        let mut engine = visit_engine(source);
        let mut now = 0.0;
        let clock = engine.live_clock(Box::new(move || {
            now += 1.0;
            now
        }));
        assert_eq!(clock, Verdict::Accepted);
        engine.open("/").unwrap();
        present(&mut engine);
        for term in ["first", "second"] {
            post(&mut engine, "input-0", Some(term));
            let asked = lookup(&mut engine, term);
            assert_eq!(engine.deliver(&asked, reply(term)), Verdict::Accepted);
            present(&mut engine);
            assert_text(&mut engine, "hits-0", term);
        }
    }
}

fn edit_one_visit(source: &str) {
    let mut engine = visit_engine(source);
    engine.open("/").unwrap();
    present(&mut engine);
    assert!(engine.take_work().is_empty());
    post(&mut engine, "input-0", Some("old"));
    let old = lookup(&mut engine, "old");
    post(&mut engine, "input-0", Some("first"));
    let first = lookup(&mut engine, "first");
    assert_eq!(engine.deliver(&first, reply("Notes")), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.deliver(&old, reply("Older")), Verdict::Cancelled);
    post(&mut engine, "push-0", None);
    let second = lookup(&mut engine, "second");
    post(&mut engine, "toggle-1", None);
    assert!(engine.take_work().is_empty());
    assert_eq!(engine.deliver(&second, reply("Gated")), Verdict::Cancelled);
    // A closed gate drops the answer of this visit only (LLP 1161.002 D2).
    post(&mut engine, "toggle-1", None);
    let second = lookup(&mut engine, "second");
    assert_eq!(engine.deliver(&second, reply("Second")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "hits-1", "Second");
    post(&mut engine, "toggle-1", None);
    assert_text(&mut engine, "hits-1", "");
    post(&mut engine, "input-1", Some("last"));
    assert!(engine.take_work().is_empty());
    post(&mut engine, "toggle-1", None);
    let last = lookup(&mut engine, "last");
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.deliver(&last, reply("Retired")), Verdict::Cancelled);
    assert!(engine.take_work().is_empty());
    assert_text(&mut engine, "draft-0", "first");
    assert_text(&mut engine, "hits-0", "Notes");
}

#[track_caller]
pub(super) fn assert_text(engine: &mut CoreEngine, id: &str, value: &str) {
    let Answered::Node(Some(node)) = engine.sync(Question::Find { test_id: id.into() }).unwrap()
    else {
        panic!("missing {id}")
    };
    let Answered::Texts(words) = engine.sync(Question::Text { node }).unwrap() else {
        panic!("missing text")
    };
    assert_eq!(words.join(""), value);
}

#[test]
fn a_query_default_does_not_read_a_derive_named_like_its_helper() {
    let source = SEARCH
        .replace(r#"?q: string = """#, r#"?q: string = "all""#)
        .replace("component App:", "component App:\n  derive isEmpty = true");
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    lookup(&mut engine, "all");
}

fn search_with_refresh() -> (CoreEngine, exact_core_engine::Capability) {
    let mut engine = visit_engine(
        r#"
routes nav:
  search "/" ?q: string = "" Search
source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"
component App:
  resource config = lookup("config") as shape string
  action reloadConfig:
    refresh config
  provide:
    reloadConfig = reloadConfig
    busy = pending(config)
  view:
    main:
      if true:
        Panel()
      outlet
component Panel:
  inject:
    reloadConfig: action
  state count = 0
  action update:
    count = count + 1
    reloadConfig()
  view:
    button "Reload" press=update testId="panel"
component Search:
  props:
    visitId: string
    q: string
  inject:
    reloadConfig: action
    busy: bool
  state query = q
  resource hits = lookup(query) when !busy as shape string
  action update:
    query = "edited"
    reloadConfig()
  action another:
    nav = push(nav, path("search", q="second"))
  view:
    column:
      text hits
      button "Edit" press=update testId=`edit-${visitId}`
      button "Push" press=another testId=`push-${visitId}`
"#,
    );
    engine.open("/").unwrap();
    present(&mut engine);
    let config = lookup(&mut engine, "config");
    assert_eq!(engine.deliver(&config, reply("Ready")), Verdict::Accepted);
    present(&mut engine);
    let first = lookup(&mut engine, "");
    (engine, first)
}

#[test]
fn a_panel_refresh_can_wake_a_route_outside_its_context() {
    let (mut engine, first) = search_with_refresh();
    post(&mut engine, "panel", None);
    lookup(&mut engine, "config");
    assert_eq!(engine.deliver(&first, reply("Old")), Verdict::Cancelled);
}

#[test]
fn a_refresh_with_an_edit_closes_the_gate_on_both_visits() {
    let (mut engine, first) = search_with_refresh();
    post(&mut engine, "push-0", None);
    let second = lookup(&mut engine, "second");
    post(&mut engine, "edit-1", None);
    lookup(&mut engine, "config");
    for ticket in [first, second] {
        assert_eq!(engine.deliver(&ticket, reply("Old")), Verdict::Cancelled);
    }
}

fn delayed_outlet() -> CoreEngine {
    let source = SEARCH
        .replace(
            "component App:",
            r#"component App:
  state ready = false
  state defaultQuery = "v1"
  provide:
    defaultQuery = defaultQuery
  action show:
    defaultQuery = ready ? "v3" : "v2"
    ready = true
  action toggle:
    ready = !ready"#,
        )
        .replace(
            "      outlet",
            r#"      button "Show" press=show testId="show"
      button "Toggle" press=toggle testId="outlet"
      if ready:
        outlet"#,
        )
        .replace(
            "state query = q",
            "inject:\n    defaultQuery: string\n  state query = defaultQuery",
        );
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    engine
}

#[test]
fn a_delayed_outlet_uses_the_draft_at_mount() {
    let mut engine = delayed_outlet();
    let first = lookup(&mut engine, "v1");
    post(&mut engine, "show", None);
    assert_text(&mut engine, "draft-0", "v2");
    let current = lookup(&mut engine, "v2");
    assert_eq!(engine.deliver(&first, reply("Old")), Verdict::Cancelled);
    assert_eq!(
        engine.deliver(&current, reply("Current")),
        Verdict::Accepted
    );
    present(&mut engine);
    post(&mut engine, "show", None);
    assert!(engine.take_work().is_empty());
    assert_text(&mut engine, "draft-0", "v2");
    assert_text(&mut engine, "hits-0", "Current");
    post(&mut engine, "outlet", None);
    assert!(engine.take_work().is_empty());
    post(&mut engine, "outlet", None);
    assert_text(&mut engine, "draft-0", "v3");
    lookup(&mut engine, "v3");
}

#[test]
fn a_remounted_outlet_searches_with_the_reset_draft() {
    let mut engine = delayed_outlet();
    lookup(&mut engine, "v1");
    post(&mut engine, "outlet", None);
    post(&mut engine, "input-0", Some("edited"));
    let edited = lookup(&mut engine, "edited");
    post(&mut engine, "outlet", None);
    assert!(engine.take_work().is_empty());
    post(&mut engine, "outlet", None);
    assert_text(&mut engine, "draft-0", "v1");
    lookup(&mut engine, "v1");
    assert_eq!(engine.deliver(&edited, reply("Late")), Verdict::Cancelled);
}

#[test]
fn unrelated_initializer_errors_do_not_suggest_moving_a_source() {
    for resource in [
        "lookup(q) as shape string",
        "exactViewport() as shape Extent",
    ] {
        let source = format!(
            r#"type Extent = {{
  width: number,
}}
routes nav:
  search "/" ?q: string = "" Search
component App:
  view:
    main:
      outlet
component Search:
  props:
    q: string
  state broken = broken
  resource fact = {resource}
  view:
    text q
"#
        );
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "type-initializer-scope", "{error}");
        assert!(
            !error.message.contains("visit request"),
            "{resource}: {error}"
        );
    }
}

#[test]
fn editor_steps_belong_to_the_visit_that_opened_them() {
    let source = include_str!("../../../../contract/tests/fixtures/editor-steps.contract");
    for list in ["/cards", "/archive"] {
        let mut engine = visit_engine(source);
        let editor = format!("{list}/7/edit");
        let sentence = format!("{editor}/sentence");
        assert_eq!(engine.open(&sentence).unwrap(), sentence);
        let initial = engine.take_revision().unwrap().unwrap();
        let sheet = initial
            .entries
            .iter()
            .find(|e| e.presentation == Presentation::Sheet as u32)
            .unwrap();
        let editor_visit = sheet.visit;
        assert!(initial
            .entries
            .iter()
            .any(|e| e.presentation == Presentation::Push as u32
                && e.modal_group == sheet.modal_group));
        ack(&mut engine, &initial);
        post(&mut engine, "back", None);
        assert_eq!(engine.url(), editor);
        dispatch(&mut engine, "pick", None);
        assert_eq!(engine.url(), format!("{editor}/picker"));
        let opened = engine.take_revision().unwrap().unwrap();
        let picker = opened
            .entries
            .iter()
            .find(|e| e.visit != editor_visit && e.presentation == Presentation::Sheet as u32)
            .unwrap();
        assert_ne!(sheet.modal_group, picker.modal_group);
        ack(&mut engine, &opened);
        assert_eq!(engine.dismiss_modal(picker.visit), Verdict::Accepted);
        present(&mut engine);
        assert_eq!(engine.url(), editor);
        assert_eq!(engine.dismiss_modal(editor_visit), Verdict::Accepted);
        assert_eq!(engine.url(), list);
    }
}

const LIBRARY: &str = r#"
routes nav:
  library "/" Library:
    preview "/preview" Preview:
      author "/author" Author
    saved "/saved" Saved
    book "/books/:id: uint" ?q: string = "" Book
    tag "/tags/:name" Tag

component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet

component Library:
  view:
    text "Library"

component Preview:
  view:
    column:
      text "Preview"

component Book(id: number, q: string):
  view:
    text q

component Tag(name: string):
  view:
    text name

component Saved:
  view:
    text "Saved" testId="saved"

component Author:
  state draft = ""
  view:
    scroll height=300 testId="profile":
      input bind=draft aria-label="Draft" testId="input"
      text draft testId="draft"
"#;

#[test]
fn replacing_a_covered_visit_keeps_the_author_draft() {
    let mut engine = visit_engine(LIBRARY);
    engine.open("/author").unwrap();
    let initial = engine.take_revision().unwrap().unwrap();
    let [_, preview, author] = initial.entries.as_slice() else {
        panic!("expected three visits")
    };
    ack(&mut engine, &initial);
    post(&mut engine, "input", Some("kept"));
    let profile = || Question::Find {
        test_id: "profile".into(),
    };
    let before = engine.sync(profile()).unwrap();
    assert_eq!(
        engine.replace_covered(preview.visit, "/saved"),
        Verdict::Accepted
    );
    assert_eq!(engine.url(), "/author");
    assert_eq!(engine.back_top_visit(), Some(author.visit));
    assert!(matches!(before, Answered::Node(Some(_))));
    assert_eq!(engine.sync(profile()).unwrap(), before);
    assert_text(&mut engine, "draft", "kept");
    let change = engine.take_revision().unwrap().unwrap();
    let saved = change
        .entries
        .iter()
        .find(|e| e.visit > author.visit)
        .unwrap();
    assert_eq!(saved.order, preview.order);
    ack(&mut engine, &change);
    assert_eq!(
        engine.replace_covered(preview.visit, "/preview"),
        Verdict::Accepted
    );
    assert!(engine.take_revision().unwrap().is_none());
    for (url, visit) in [("/saved", Some(saved.visit)), ("/", None)] {
        assert_eq!(engine.post(Event::Back), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.url(), url);
        assert_eq!(engine.back_top_visit(), visit);
        present(&mut engine);
    }
}

/// The app of the guide's "Replace a screen under the current one".
fn guide_draft() -> String {
    const GUIDE: &str = include_str!("../../../../docs/site/pages/navigation.md");
    let (_, section) = GUIDE
        .split_once("### Replace a screen under the current one\n")
        .unwrap();
    let (_, app) = section.split_once("```contract\n").unwrap();
    let (app, _) = app.split_once("\n```").unwrap();
    [
        (r#""New draft""#, "new"),
        (r#""Save""#, "save"),
        (r#""Contact" href"#, "contact"),
        (r#"aria-label="Note""#, "note"),
        (r#"h1 "Draft""#, "draft"),
        ("h1 `Document ${id}`", "document"),
    ]
    .into_iter()
    .fold(format!("{app}\n"), |app, (part, id)| {
        assert_eq!(app.matches(part).count(), 1, "{part}");
        let named = match part.strip_suffix(" href") {
            Some(label) => format!(r#"{label} testId="{id}" href"#),
            None => format!(r#"{part} testId="{id}""#),
        };
        app.replace(part, &named)
    })
}

fn find(engine: &mut CoreEngine, id: &str) -> Answered {
    engine.sync(Question::Find { test_id: id.into() }).unwrap()
}

/// Save the draft and take the request.
fn save(engine: &mut CoreEngine) -> exact_core_engine::Capability {
    post(engine, "save", None);
    let mut work = engine.take_work();
    assert_eq!(work.len(), 1);
    work.pop().unwrap().capability
}

fn saved() -> Reply {
    Reply::Response {
        status: 200,
        headers: vec![],
        body: br#"{"id":"7"}"#.to_vec(),
    }
}

#[test]
fn back_previews_the_document_that_a_covered_draft_became() {
    let mut engine = visit_engine(&guide_draft());
    engine.open("/").unwrap();
    present(&mut engine);
    dispatch(&mut engine, "new", None);
    let opened = engine.take_revision().unwrap().unwrap();
    ack(&mut engine, &opened);
    let draft = engine.back_top_visit().unwrap();
    let place = opened.entries.iter().find(|e| e.visit == draft).unwrap();
    let request = save(&mut engine);
    post(&mut engine, "contact", None);
    let contact = engine.back_top_visit().unwrap();
    post(&mut engine, "note", Some("Call at six"));
    let note = find(&mut engine, "note");

    assert_eq!(engine.deliver(&request, saved()), Verdict::Accepted);
    // The revision before any Back mounts the document in the draft's place, so an
    // interactive gesture uncovers it from its first frame.
    let preview = engine.take_revision().unwrap().unwrap();
    let document = preview
        .entries
        .iter()
        .find(|e| e.order == place.order)
        .unwrap();
    assert_ne!(document.visit, draft);
    assert_text(&mut engine, "document", "Document 7");
    assert_eq!(find(&mut engine, "draft"), Answered::Node(None));
    ack(&mut engine, &preview);

    // A cancelled gesture posts nothing. The contact and its field are the same.
    assert_eq!(engine.url(), "/contact");
    assert_eq!(engine.back_top_visit(), Some(contact));
    assert_eq!(find(&mut engine, "note"), note);
    assert!(engine.take_revision().unwrap().is_none());

    let under = document.visit;
    assert_eq!(engine.post_back_fenced(Some(contact)), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.url(), "/documents/7");
    assert_eq!(engine.back_top_visit(), Some(under));
}

#[test]
fn a_late_save_leaves_a_later_draft_and_a_draft_on_top_alone() {
    let mut engine = visit_engine(&guide_draft());
    engine.open("/").unwrap();
    present(&mut engine);
    post(&mut engine, "new", None);
    let first = engine.back_top_visit();
    let request = save(&mut engine);
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "new", None);
    let second = engine.back_top_visit();
    assert_ne!(first, second);
    post(&mut engine, "contact", None);
    assert_eq!(engine.deliver(&request, saved()), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.url(), "/contact");
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.url(), "/draft");
    assert_eq!(engine.back_top_visit(), second);

    let request = save(&mut engine);
    assert_eq!(engine.deliver(&request, saved()), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.url(), "/draft");
    assert_eq!(engine.back_top_visit(), second);
}

/// The commit reads the location of the top visit alone, so the call has to read this one.
#[test]
fn a_covered_location_with_a_refused_parameter_changes_nothing() {
    let source = LIBRARY
        .replace(
            "component App:\n",
            "component App:\n  action change(url: string):\n    nav = replaceCovered(nav, 1, url)\n",
        )
        .replace(
            "    main navigationKey=`${top(nav).id}`:\n",
            r#"    main navigationKey=`${top(nav).id}`:
      button "Bad" press=change("/books/abc") testId="bad"
      button "Good" press=change("/books/12") testId="good"
"#,
        );
    let mut engine = visit_engine(&source);
    engine.open("/author").unwrap();
    let initial = engine.take_revision().unwrap().unwrap();
    assert_eq!(initial.entries[1].visit, 1);
    ack(&mut engine, &initial);
    for (press, url) in [("bad", "/preview"), ("good", "/books/12")] {
        post(&mut engine, press, None);
        assert_eq!(engine.url(), "/author");
        assert_eq!(engine.post(Event::Back), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.url(), url);
        engine.open("/author").unwrap();
        present(&mut engine);
    }
}

#[test]
fn refused_covered_destination_keeps_back_available() {
    for url in ["/books/abc", "/books/1?q=a&q=b", "/tags/a%2Fb"] {
        let mut engine = visit_engine(LIBRARY);
        engine.open("/author").unwrap();
        let initial = engine.take_revision().unwrap().unwrap();
        let preview = initial.entries[1].visit;
        ack(&mut engine, &initial);
        assert_eq!(
            engine.replace_covered(preview, url),
            Verdict::CommitRefused,
            "{url}"
        );
        assert_eq!(engine.url(), "/author");
        assert_eq!(engine.back_top_visit(), Some(initial.entries[2].visit));
        assert!(engine.take_revision().unwrap().is_none());
        assert_eq!(engine.post(Event::Back), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.url(), "/preview");
        assert_eq!(engine.back_top_visit(), Some(preview));
    }
}

#[cfg(exact_confirm_leave)]
#[test]
fn replacing_a_dirty_covered_visit_reports_refusal() {
    let source = LIBRARY.replace("column:", "column -exact-confirm-leave=true:");
    let mut engine = visit_engine(&source);
    engine.open("/author").unwrap();
    let initial = engine.take_revision().unwrap().unwrap();
    let preview = initial.entries[1].visit;
    ack(&mut engine, &initial);
    assert_eq!(
        engine.replace_covered(preview, "/saved"),
        Verdict::CommitRefused
    );
    assert_eq!(engine.departing_visits(), &[preview]);
    assert_eq!(engine.url(), "/author");
    assert!(engine.take_revision().unwrap().is_none());
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.back_top_visit(), Some(preview));
    assert_eq!(engine.url(), "/preview");
}

#[test]
fn dependent_reads_follow_their_own_visit() {
    let source = SEARCH
        .replace("derive term = query", "derive term = item")
        .replace(
            "resource hits",
            "resource item = lookup(query) as shape string else empty()\n  resource hits",
        );
    let mut engine = visit_engine(&source);
    engine.open("/?q=first").unwrap();
    present(&mut engine);
    let first = lookup(&mut engine, "first");
    post(&mut engine, "push-0", None);
    let second = lookup(&mut engine, "second");
    assert_eq!(engine.deliver(&second, reply("B")), Verdict::Accepted);
    present(&mut engine);
    let b = lookup(&mut engine, "B");
    assert_eq!(engine.deliver(&first, reply("A")), Verdict::Accepted);
    present(&mut engine);
    let a = lookup(&mut engine, "A");
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.deliver(&b, reply("Late")), Verdict::Cancelled);
    assert_eq!(engine.deliver(&a, reply("First")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "hits-0", "First");
    assert!(engine.take_work().is_empty());
}

#[test]
fn dependent_read_waits_for_the_visit_to_replace_its_placeholder() {
    let mut engine = visit_engine(
        r#"
routes nav:
  home "/" Home

type Item = { id: string }
source load() -> Item:
  url "https://notes.example/search?q=first"
source details(id: string) -> string:
  url "https://notes.example/search?q={id}"

component App:
  view:
    main:
      outlet

component Home:
  resource item = load() as shape Item else empty(id="loading")
  resource detail = details(item.id) when item.id != "loading" as shape string
  view:
    column:
      text item.id testId="id"
      text detail testId="detail"
"#,
    );
    engine.open("/").unwrap();
    present(&mut engine);
    let first = lookup(&mut engine, "first");
    assert_text(&mut engine, "id", "loading");
    let answer = Reply::Response {
        status: 200,
        headers: vec![],
        body: br#"{"id":"A"}"#.to_vec(),
    };
    assert_eq!(engine.deliver(&first, answer), Verdict::Accepted);
    present(&mut engine);
    let detail = lookup(&mut engine, "A");
    assert_eq!(engine.deliver(&detail, reply("Ready")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "detail", "Ready");
    assert!(engine.take_work().is_empty());
}

#[test]
fn explicit_stack_keeps_picker_reads_with_the_visit() {
    let source = r#"
source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

routes nav:
  home "/":
    search "/search"
    pick "/pick" modal

component App:
  action pick:
    nav = push(nav, path("pick"))
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          text "Home"
        elif e.name == "search" || e.name == "pick":
          column navigationKey=`${e.id}`:
            Picker(visitId=`${e.id}`, open=pick)

component Picker:
  props:
    visitId: string
    open: action
  state term = ""
  resource hits = lookup(term) when term != "" as shape string else empty()
  view:
    column:
      input bind=term aria-label="Search" testId=`input-${visitId}`
      text (pending(hits) ? "waiting" : failed(hits) ? "error" : hits) testId=`result-${visitId}`
      button "Pick" press=open testId=`pick-${visitId}`
"#;
    let mut engine = visit_engine(source);
    engine.open("/search").unwrap();
    present(&mut engine);
    post(&mut engine, "input-1", Some("first"));
    let first = lookup(&mut engine, "first");
    assert_eq!(engine.deliver(&first, reply("Notes")), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "pick-1", None);
    post(&mut engine, "input-2", Some("second"));
    let old = lookup(&mut engine, "second");
    assert_text(&mut engine, "result-2", "waiting");
    assert_text(&mut engine, "result-1", "Notes");
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "pick-1", None);
    assert_text(&mut engine, "result-3", "");
    post(&mut engine, "input-3", Some("second"));
    let new = lookup(&mut engine, "second");
    assert_eq!(engine.deliver(&old, reply("Late")), Verdict::Cancelled);
    assert_text(&mut engine, "result-3", "waiting");
    let failure = Reply::Failed {
        kind: FailureKind::Network,
        message: "offline".into(),
    };
    assert_eq!(engine.deliver(&new, failure), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "result-3", "error");
    assert_text(&mut engine, "result-1", "Notes");
}
