use super::*;
use crate::{child::Journal, urls, walk, Options};
use exact_core_engine::{Compiled, CoreEngine};

const APP: &str = r#"type Order = { id: string }
api shop:
  url "https://shop.example"
  source buy(item: string) -> Order:
    post "/orders/{operation}"
    header "Idempotency-Key" "{operation}"
    body json
component App:
  state result = ""
  mutation bought as shape Order
    keep 5m
    then thanks
    on failed(e):
      result = e.code
  action thanks:
    result = "done"
  action buy:
    send bought = shop.buy("ticket")
  view:
    column:
      button press=buy testId="buy":
        text "Buy"
      text result
"#;

fn grid(source: &str) -> (Checks, Walked, Plan) {
    grid_with(source, engine::prepare)
}

fn grid_with(source: &str, prepare: fn(CoreEngine) -> CoreEngine) -> (Checks, Walked, Plan) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let compiled = Compiled::new(&path).unwrap();
    let plan = compiled.plan();
    let projection = urls::Projection::new(plan).unwrap();
    let journal = Journal::default();
    let ctx = Context::new("", &journal, &projection, plan);
    let make = || CoreEngine::compiled_for_verification(&compiled, crate::SESSION).map(prepare);
    let walked = walk::walk(
        &make,
        &mut World::new(None),
        &["/".into()],
        &ctx,
        &Options { depth: 2, budget: 400, ..Options::default() },
    )
    .unwrap();
    (walked.kept, walked.walked, plan.clone())
}

#[test]
fn every_cell_holds_for_a_kept_mutation() {
    let start = std::time::Instant::now();
    let (checks, walked, plan) = grid(APP);
    let claim = checks.claim(&plan, &walked).unwrap();
    println!("one kept mutation: {} cells in {:?}", checks.cells(), start.elapsed());
    assert_eq!(checks.cells(), Cell::all(false).count() as u64);
    assert_eq!(claim.verdict(), "held", "{}; gap={:?}", claim.detail(), checks.gap());
    assert!(start.elapsed() <= std::time::Duration::from_secs(5));
}

fn closed() -> String {
    APP.replace(
        "component App:",
        "  source close() -> Order?:\n    post \"/orders/{operation}/close\"\ncomponent App:",
    )
    .replace("    keep 5m", "    keep 5m\n    closes shop.close within 30d")
}

fn fixture<T>(source: &str, run: impl FnOnce(&engine::Plans, &[Input]) -> T) -> T {
    use exact_engine_api::Engine;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let compiled = Compiled::new(&path).unwrap();
    let mut core = engine::prepare(CoreEngine::compiled_for_verification(&compiled, 701).unwrap());
    core.open("/").unwrap();
    World::new(None).settle(&mut core, &mut Released::default()).unwrap();
    let button = core.named_controls("Buy").unwrap()[0];
    let plans = engine::Plans::new(&core).unwrap();
    run(&plans, &[Input::Open("/".into()), Input::Press(button)])
}

#[test]
fn every_form_runs_the_grid_once_per_mutation() {
    let owned = APP
        .replace("  state result", "  state owner = \"first\"\n  state result")
        .replace("keep 5m", "keep 5m for some(owner)");
    let queued =
        APP.replace("mutation bought as shape Order", "mutation bought as shape Order queue");
    let mut failures = vec![];
    for (source, scoped) in [(owned, true), (queued, false), (closed(), false)] {
        let (checks, walked, plan) = grid(&source);
        let claim = checks.claim(&plan, &walked).unwrap();
        println!(
            "form scoped={scoped}, queue={}, closes={}: {} in {} ms",
            source.contains("queue"),
            source.contains("closes"),
            claim.detail(),
            walked.elapsed_ms
        );
        if claim.verdict() != "held" {
            failures.push(format!("{}; gap={:?}", claim.detail(), checks.gap()));
        }
        assert_eq!(checks.mutations.len(), 1);
        assert_eq!(checks.cells(), Cell::all(scoped).count() as u64);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn no_keep_has_no_grid_claim_and_an_unreachable_send_is_unknown() {
    let (checks, walked, plan) =
        grid(&APP.replace("    keep 5m\n", "").replace("{operation}", "plain"));
    assert!(checks.claim(&plan, &walked).is_none());
    assert_eq!(checks.cells(), 0);
    assert!(checks.mutations.is_empty());
    let (checks, walked, plan) =
        grid(&APP.replace("      button press=buy testId=\"buy\":\n        text \"Buy\"\n", ""));
    let claim = checks.claim(&plan, &walked).unwrap();
    assert_eq!(claim.verdict(), "unknown");
    assert!(format!("{:?}", claim.outcome()).contains("no reachable press sends bought"));
}

use exact_core_engine::Capability;
use exact_engine_api::{Engine, Reply, Work};
use exact_kept::Record;
use exact_plan::Value;
use server::{Decision, Model, Request, Server};

#[derive(Clone, Copy, Debug)]
pub(super) enum ServerFault {
    IgnoresId,
    AcceptsOld,
    ForgetsRefusal,
    DoesNotClose,
    ForgetsEarly,
    DoesNotClaim,
    LosesClaim,
    NoConflict,
}
pub(super) struct Broken {
    model: Model,
    fault: ServerFault,
    finishes: usize,
}
impl Broken {
    pub(super) fn new(fault: ServerFault) -> Self {
        Self {
            model: Model::new(
                Reply::Response {
                    status: 200,
                    headers: vec![],
                    body: br#"{"id":"order"}"#.to_vec(),
                },
                30 * 86_400_000,
            ),
            fault,
            finishes: 0,
        }
    }
}
impl Server for Broken {
    fn request(&mut self, request: &Request, now: i64) -> Option<Reply> {
        self.expire(now);
        match self.fault {
            ServerFault::IgnoresId => {
                self.model.entries.remove(&request.id);
            }
            ServerFault::ForgetsRefusal
                if self
                    .model
                    .entries
                    .get(&request.id)
                    .is_some_and(|e| matches!(e.decision, Decision::Refused(_))) =>
            {
                self.model.entries.remove(&request.id);
            }
            ServerFault::DoesNotClaim => return None,
            ServerFault::NoConflict
                if self
                    .model
                    .entries
                    .get(&request.id)
                    .is_some_and(|e| matches!(e.decision, Decision::Working)) =>
            {
                return Some(server::status(503))
            }
            ServerFault::LosesClaim
                if self
                    .model
                    .entries
                    .get(&request.id)
                    .is_some_and(|e| matches!(e.decision, Decision::Working)) =>
            {
                self.model.log.push((request.id.clone(), request.owner.clone()));
                self.model.entries.remove(&request.id);
            }
            _ => {}
        }
        let mut request = request.clone();
        if matches!(self.fault, ServerFault::AcceptsOld) {
            request.since = now;
        }
        self.model.request(&request, now)
    }
    fn finish(&mut self, request: &Request, now: i64, _: bool) -> Reply {
        if matches!(self.fault, ServerFault::DoesNotClaim) {
            self.model.entries.remove(&request.id);
            let _ = self.model.request(request, now);
        }
        let refuse = matches!(self.fault, ServerFault::ForgetsRefusal) && self.finishes == 0;
        self.finishes += 1;
        self.model.finish(request, now, refuse)
    }
    fn close(&mut self, request: &Request, now: i64) -> Reply {
        self.expire(now);
        if matches!(self.fault, ServerFault::DoesNotClose) {
            return server::none();
        }
        self.model.close(request, now)
    }
    fn expire(&mut self, now: i64) {
        if matches!(self.fault, ServerFault::ForgetsEarly) && now > engine::EPOCH + 300_000 {
            self.model.entries.clear();
        }
        self.model.expire(now);
    }
    fn work(&self) -> &[(String, String)] {
        self.model.work()
    }
    fn excludes_work(&self, request: &Request, now: i64) -> bool {
        self.model.excludes_work(request, now)
    }
}

#[test]
fn the_six_broken_servers_refute_the_named_statement() {
    use Interruption::*;
    use Point::*;
    fixture(&closed(), |plans, path| {
        for (fault, cell, statement) in [
            (ServerFault::IgnoresId, Cell(Worked, Disconnect), 1),
            (ServerFault::AcceptsOld, Cell(Worked, Late), 1),
            (ServerFault::ForgetsRefusal, Cell(Worked, SaveFails), 4),
            (ServerFault::DoesNotClose, Cell(BytesLeft, Late), 4),
            (ServerFault::ForgetsEarly, Cell(Worked, Late), 4),
            (ServerFault::DoesNotClaim, Cell(Working, Disconnect), 1),
        ] {
            let report = cell::run_server(
                plans,
                0,
                path,
                cell,
                &mut World::new(None),
                &mut Broken::new(fault),
                false,
            )
            .unwrap();
            let fault_text =
                report.fault.unwrap_or_else(|| panic!("{fault:?} held: {:?}", report.trace));
            assert!(
                fault_text.starts_with(&format!("statement {statement}:")),
                "{fault:?} {cell:?}: {fault_text}"
            );
            println!("caught {fault:?} at {cell:?}: {fault_text}");
        }
    });
}

#[test]
fn closing_cells_replay_to_quiescence() {
    fixture(&closed(), |plans, path| {
        let mut errors = vec![];
        for cell in Cell::all(false) {
            if let Err(why) = cell::run(plans, 0, path, cell, &mut World::new(None)) {
                errors.push(format!("{cell:?}: {why}"));
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    });
}

#[test]
fn an_app_without_keep_keeps_the_seven_fact_receipt() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.contract"),
        APP.replace("    keep 5m\n", "").replace("{operation}", "plain"),
    )
    .unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options { depth: 1, budget: 400, ..Options::default() },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    assert_eq!(receipt.claims().iter().map(Claim::fact).collect::<Vec<_>>(), Fact::ALL);
    let json = serde_json::to_string(&receipt).unwrap();
    assert!(!json.contains("kept-interruptions"));
    assert!(!json.contains("\"mutation\":"));
}

#[test]
fn generated_answers_use_the_saved_pointer_and_requests_keep_their_headers() {
    let source = APP.replace("    body json", "    body json\n    pointer \"/payload/a~1b\"");
    fixture(&source, |plans, path| {
        for wrapped in [false, true] {
            let mut world = World::new(None);
            let mut window = engine::Window::new(
                &plans.original,
                exact_kept_store::Memory::new(71),
                701,
                engine::EPOCH,
            )
            .unwrap();
            window.replay(path, &mut world).unwrap();
            let mut work = window.take("bought").pop().unwrap();
            assert!(window.request(&work).is_ok());
            let original = work.headers[0].1.clone();
            work.headers[0].1 = "changed".into();
            assert!(window.request(&work).unwrap_err().contains("saved bytes"));
            work.headers[0].1 = original;
            let answer = Reply::Response {
                status: 200,
                headers: vec![],
                body: br#"{"id":"answer"}"#.to_vec(),
            };
            let answer = if wrapped { window.packet(&work, answer) } else { answer };
            window.deliver(&work, answer);
            window.pump(&mut world).unwrap();
            assert_eq!(
                window.read(0).unwrap().1 != Value::NONE,
                wrapped,
                "an unprojected answer must not fit the saved pointer"
            );
        }
    });
}

#[test]
fn a_timer_prefix_and_two_mutations_replay_each_operation() {
    let source = APP
        .replace("  state result", "  state ticks = 0\n  action tick:\n    ticks = ticks + 1\n  task ticker mount:\n    every(1, tick)\n  mutation other as shape Order\n    keep 5m\n  state result")
        .replace("    send bought = shop.buy(\"ticket\")", "    send bought = shop.buy(\"ticket\")\n    send other = shop.buy(\"other\")")
        .replace("      button press=buy testId=\"buy\":\n        text \"Buy\"", "      if ticks > 0:\n        button press=buy testId=\"buy\":\n          text \"Buy\"");
    let (checks, walked, plan) = grid(&source);
    assert_eq!(checks.mutations.len(), 2);
    assert_eq!(checks.cells(), 2 * Cell::all(false).count() as u64);
    assert!(checks.gap().is_none(), "{:?}", checks.gap());
    assert!(checks.claim(&plan, &walked).is_some());
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    let compiled = Compiled::new(&app).unwrap();
    for mirror_clock in [true, false] {
        let mut world = World::new(None);
        let mut window =
            engine::Window::new(&compiled, exact_kept_store::Memory::new(17), 701, engine::EPOCH)
                .unwrap();
        window.replay(&[Input::Open("/".into())], &mut world).unwrap();
        if mirror_clock {
            window.input(&Input::Timer(1.)).unwrap();
        } else {
            crate::walk::post(&mut window.core, exact_engine_api::Event::Clock { by_ms: Some(1.) });
        }
        window.pump(&mut world).unwrap();
        let button = window.core.named_controls("Buy").unwrap()[0];
        window.input(&Input::Press(button)).unwrap();
        window.pump(&mut world).unwrap();
        let records = window.records();
        assert_eq!(records.len(), 2);
        let matches = records.iter().all(|record| record.since == engine::EPOCH + 1);
        assert_eq!(
            matches, mirror_clock,
            "the replay refuses an engine clock without its wall clock"
        );
    }
}

#[test]
fn the_kept_receipt_uses_the_runtime_and_states_its_assumption() {
    let dir = tempfile::tempdir().unwrap();
    let source = APP
        .replace("component App:", "component App:\n  mutation other as shape Order\n    keep 5m");
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options { depth: 1, budget: 400, ..Options::default() },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(receipt.kept_claim("other").unwrap().verdict(), "unknown");
    assert_eq!(receipt.claims().iter().filter(|c| c.fact() == Fact::KeptInterruptions).count(), 2);
    assert!(claim.detail().starts_with("34 interruption cells"), "{}", claim.detail());
    assert!(claim.assumes().iter().any(|why| why.contains("does not test the app's server")));
    let (missing, walked, plan) = grid_with(APP, std::convert::identity);
    assert_eq!(missing.claim(&plan, &walked).unwrap().verdict(), "unknown");
    assert_eq!(missing.cells(), 0);
}

#[test]
fn disabled_controls_and_multiple_sends_hold() {
    for source in [
        APP.replace("testId=\"buy\"", "testId=\"buy\" disabled=pending(bought)"),
        APP.replace("      button press=buy testId=\"buy\":\n        text \"Buy\"", "      if pending(bought):\n        text \"Waiting\"\n      else:\n        button press=buy testId=\"buy\":\n          text \"Buy\""),
        APP.replace("mutation bought as shape Order", "mutation bought as shape Order queue")
            .replace(
                "    send bought = shop.buy(\"ticket\")",
                "    send bought = shop.buy(\"ticket\")\n    send bought = shop.buy(\"another\")",
            ),
        closed().replace("      result = e.code", "      result = e.code\n      bought = none"),
        closed().replace("    on failed(e):\n      result = e.code\n", ""),
    ] {
        let (checks, walked, plan) = grid(&source);
        let claim = checks.claim(&plan, &walked).unwrap();
        assert_eq!(claim.verdict(), "held", "{} {:?}", claim.detail(), checks.gap());
    }
}

#[test]
fn an_empty_owner_has_owner_cells() {
    let source = APP.replace("keep 5m", "keep 5m for \"\"");
    let (checks, walked, plan) = grid(&source);
    assert_eq!(checks.cells(), Cell::all(true).count() as u64);
    assert_eq!(checks.claim(&plan, &walked).unwrap().verdict(), "held");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Vanished,
    ThenLost,
    FailedLost,
    NoConflict,
    Cancelled,
    ExtraSend,
    Unclaimed,
    MarkLate,
    OwnerLeak,
    NeverRests,
}

#[derive(Default)]
pub(super) struct State {
    pub seed: Option<Fault>,
    pub id: u64,
    pub lost: bool,
    pub injected: std::cell::Cell<bool>,
    pub extra: Option<Work<Capability>>,
}
const EXTRA_ID: &str = "01a3185c-5000-7f69-8139-05ef66450889";
pub(super) fn read(
    window: &engine::Window,
    mut read: Option<(String, Value, Value, Value)>,
) -> Option<(String, Value, Value, Value)> {
    if let Some((owner, answer, failure, operation)) = &mut read {
        if window.test.seed == Some(Fault::Vanished) && window.test.id == 703 {
            *answer = Value::NONE;
            *failure = Value::NONE;
            *operation = Value::NONE;
        }
        if window.test.seed == Some(Fault::OwnerLeak) && owner.ends_with("-grid-other-owner") {
            *answer = Value::some(Value::str("foreign"));
        }
    }
    read
}
pub(super) fn records(window: &engine::Window, mut records: Vec<Record>) -> Vec<Record> {
    if window.test.seed == Some(Fault::Vanished) && window.test.id == 703 {
        records.retain(|r| r.phase.open());
    }
    records
}
pub(super) fn release(window: &engine::Window, mut records: Vec<Record>) -> Vec<Record> {
    if window.test.seed == Some(Fault::MarkLate) {
        for record in &mut records {
            record.may_have = false;
        }
    }
    records
}
pub(super) fn events(
    window: &engine::Window,
    mut events: Vec<exact_core_engine::KeptEvent>,
) -> Vec<exact_core_engine::KeptEvent> {
    if matches!(window.test.seed, Some(Fault::ThenLost | Fault::FailedLost | Fault::NeverRests))
        && window.test.lost
        && !window.test.injected.replace(true)
    {
        if let Some(record) = window.records().first() {
            events.push(exact_core_engine::KeptEvent::Handler {
                id: record.id.clone(),
                mutation: record.mutation.clone(),
                owner: record.owner.clone(),
                failure: (window.test.seed == Some(Fault::FailedLost)).then(|| "offline".into()),
                turn: window.core.next_turn_index(),
                record: Some(record.clone()),
            });
        }
    }
    events
}
pub(super) fn second(
    first: &engine::Window,
    second: &mut engine::Window,
    work: Option<&Work<Capability>>,
) {
    second.test.seed = first.test.seed;
    second.test.id = 704;
    if first.test.seed == Some(Fault::ExtraSend) {
        if let Some(mut record) = first.records().first().cloned() {
            record.request = record.request.replace(&record.id, EXTRA_ID);
            record.id = EXTRA_ID.into();
            record.phase = exact_kept::Phase::Done;
            record.seen = true;
            record.answer = Some(
                serde_json::json!({"body": "{\"id\":\"extra\"}", "pointer": "", "graphql": false})
                    .to_string(),
            );
            exact_kept_store::Records::save(
                &mut first.store.memory.clone(),
                EXTRA_ID,
                &exact_kept::encode(&record),
            )
            .unwrap();
        }
        second.test.extra = work.cloned().map(|mut work| {
            if let Some(record) = first.records().first() {
                work.url = work.url.replace(&record.id, EXTRA_ID);
                for (_, value) in &mut work.headers {
                    *value = value.replace(&record.id, EXTRA_ID);
                }
            }
            work
        });
    }
}
pub(super) fn take(
    window: &mut engine::Window,
    target: &str,
    mut works: Vec<Work<Capability>>,
) -> Vec<Work<Capability>> {
    if target == "bought" {
        if let Some(work) = window.test.extra.take() {
            works.push(work);
        }
    }
    works
}

#[test]
fn seeded_faults_refute_receipts() {
    for (fault, statement) in [
        (Fault::Vanished, 2),
        (Fault::ThenLost, 4),
        (Fault::FailedLost, 4),
        (Fault::ExtraSend, 1),
        (Fault::Unclaimed, 1),
        (Fault::MarkLate, 2),
        (Fault::OwnerLeak, 3),
        (Fault::NeverRests, 4),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.contract"), APP.replace("keep 5m", "keep 5m for \"\""))
            .unwrap();
        let receipt = crate::verify(
            dir.path(),
            &Options {
                depth: 1,
                budget: 400,
                seed: Some(crate::Seed::KeptGrid(fault)),
                ..Options::default()
            },
            exact_session::built_carrier(),
            None,
        )
        .unwrap();
        let claim = receipt.kept_claim("bought").unwrap();
        assert_eq!(claim.verdict(), "false", "{fault:?}: {} {:?}", claim.detail(), claim.outcome());
        assert!(
            claim.detail().contains(&format!("statement {statement}:")),
            "{fault:?}: {}",
            claim.detail()
        );
        if fault == Fault::NeverRests {
            assert!(serde_json::to_string(claim).unwrap().contains("no deadline"));
        }
        println!("receipt catches {fault:?}: {}", claim.detail());
    }
}

#[test]
fn a_signed_in_queue_passes_verify() {
    let source = closed().replace("type Order", "type Account = { subject: string }\ntype Order")
        .replace("  state result", "  state account = Account(subject=\"\")\n  action signIn:\n    account = Account(subject=\"first\")\n  state result")
        .replace("mutation bought as shape Order", "mutation bought as shape Order queue")
        .replace("keep 5m", "keep 5m for account.subject")
        .replace("      result = e.code", "      result = e.code\n      bought = none")
        .replace("    send bought = shop.buy(\"ticket\")", "    send bought = shop.buy(\"ticket\")\n    send bought = shop.buy(\"next\")")
        .replace("      button press=buy testId=\"buy\":\n        text \"Buy\"", "      if account.subject == \"\":\n        button press=signIn:\n          text \"Sign in\"\n      else:\n        button press=buy testId=\"buy\" disabled=pending(bought):\n          text \"Buy\"");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options { depth: 3, budget: 400, ..Options::default() },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    assert!(
        receipt.claims().iter().all(|c| !matches!(c.verdict(), "false" | "unknown")),
        "{}",
        serde_json::to_string_pretty(&receipt).unwrap()
    );
    assert!(receipt.kept_claim("bought").unwrap().detail().starts_with("41 interruption cells"));
    let requests = receipt.claims().iter().find(|c| c.fact() == Fact::Requests).unwrap();
    assert!(serde_json::to_string(requests).unwrap().contains("belong to kept-interruptions"));
}

#[test]
fn cells_consume_the_walk_budget() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), APP).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options { depth: 1, budget: 8, ..Options::default() },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "unknown");
    assert!(serde_json::to_string(claim).unwrap().contains("budget"));
    assert!(claim.detail().starts_with("5 interruption cells"), "{}", claim.detail());
}

#[test]
fn owner_cells_replace_expression_values() {
    for (declaration, expression) in [
        ("  state owner = \"\"\n", "owner"),
        ("  state account = Identity(subject=\"\")\n", "account.subject"),
        (
            "  resource account = shop.identity() as shape Identity else empty(subject=\"\")\n",
            "account.subject",
        ),
    ] {
        let source = APP
            .replace("type Order", "type Identity = { subject: string }\ntype Order")
            .replace(
                "component App:",
                "  source identity() -> Identity:\n    get \"/identity\"\ncomponent App:",
            )
            .replace("  state result", &format!("{declaration}  state result"))
            .replace("keep 5m", &format!("keep 5m for {expression}"));
        let (checks, walked, plan) = grid(&source);
        let claim = checks.claim(&plan, &walked).unwrap();
        assert_eq!(claim.verdict(), "held", "{} {:?}", claim.detail(), checks.gap());
        assert_eq!(checks.cells(), 41);
    }
}

#[test]
fn a_handler_can_send_the_next_queued_item_in_a_plan() {
    let source = APP
        .replace("mutation bought as shape Order", "mutation bought as shape Order queue")
        .replace(
            "    result = \"done\"",
            "    if result == \"\":\n      send bought = shop.buy(\"next\")\n    result = \"done\"",
        );
    assert!(contract::compile(&source).unwrap_err().to_string().contains("analyze-then-self-send"));
    fn attach_then(core: CoreEngine) -> CoreEngine {
        let mut plan = core.plan().clone();
        let thanks = plan.actions.iter().position(|a| plan.str(a.name) == "thanks").unwrap();
        plan.mutations[0].then = Some(exact_plan::ActionsId(thanks as u32));
        let compiled = core.kept_verification_plan(plan).unwrap();
        engine::prepare(CoreEngine::compiled_for_verification(&compiled, crate::SESSION).unwrap())
    }
    let (checks, walked, plan) = grid_with(&source.replace("    then thanks\n", ""), attach_then);
    let claim = checks.claim(&plan, &walked).unwrap();
    assert_eq!(claim.verdict(), "held", "{} {:?}", claim.detail(), checks.gap());
}

pub(super) struct ScopedSeed<'a>(&'a engine::Plans, Option<Fault>);
impl Drop for ScopedSeed<'_> {
    fn drop(&mut self) {
        self.0.seed.set(self.1);
    }
}
pub(super) fn scope(plans: &engine::Plans, cell: Cell) -> ScopedSeed<'_> {
    use Interruption::*;
    use Point::*;
    let seed = plans.seed.get();
    let wanted = match seed {
        Some(Fault::Vanished) => Cell(AnswerSaved, Relaunch),
        Some(Fault::ThenLost | Fault::FailedLost | Fault::NeverRests) => {
            Cell(BytesLeft, Disconnect)
        }
        Some(Fault::ExtraSend) => Cell(BytesLeft, Window),
        Some(Fault::Cancelled) => Cell(Working, Window),
        Some(Fault::Unclaimed | Fault::NoConflict) => Cell(Working, Relaunch),
        Some(Fault::MarkLate) => Cell(BytesLeft, Relaunch),
        Some(Fault::OwnerLeak) => Cell(BytesLeft, Owner),
        None => cell,
    };
    plans.seed.set(seed.filter(|_| wanted == cell));
    ScopedSeed(plans, seed)
}

#[test]
fn cancellation_stops_between_cells() {
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };
    struct Cancel {
        resets: Arc<AtomicUsize>,
        cancelled: Arc<AtomicBool>,
    }
    impl crate::world::Answers for Cancel {
        fn answer(&mut self, _: &str, _: &[u8]) -> Reply {
            panic!("no app calls")
        }
        fn reset(&mut self) {
            if self.resets.fetch_add(1, Ordering::Relaxed) + 1 >= 20 {
                self.cancelled.store(true, Ordering::Relaxed);
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, APP).unwrap();
    let compiled = Compiled::new(&path).unwrap();
    let plan = compiled.plan();
    let projection = urls::Projection::new(plan).unwrap();
    let journal = Journal::default();
    let ctx = Context::new("", &journal, &projection, plan);
    let make =
        || CoreEngine::compiled_for_verification(&compiled, crate::SESSION).map(engine::prepare);
    let resets = Arc::new(AtomicUsize::new(0));
    let options = Options::default();
    let mut world = World::new(Some(Box::new(Cancel {
        resets: resets.clone(),
        cancelled: options.cancelled.clone(),
    })));
    let result = walk::walk(&make, &mut world, &["/".into()], &ctx, &options);
    assert!(matches!(result, Err(why) if why.contains("cancelled")));
    assert!(
        (20..=22).contains(&resets.load(Ordering::Relaxed)),
        "{} resets",
        resets.load(Ordering::Relaxed)
    );
}

#[test]
fn a_completed_handler_can_replace_a_prefix_control() {
    let source = APP.replace("  state result", "  state entered = false\n  action enter:\n    entered = true\n  state result")
        .replace("    result = \"done\"", "    entered = true\n    result = \"done\"")
        .replace("      button press=buy testId=\"buy\":\n        text \"Buy\"", "      if entered:\n        button press=buy testId=\"buy\":\n          text \"Buy\"\n      else:\n        button press=enter:\n          text \"Enter\"");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options { depth: 2, budget: 400, ..Options::default() },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{} {:?}", claim.detail(), claim.outcome());
}

pub(super) fn server(seed: Option<Fault>) -> Option<Broken> {
    match seed {
        Some(Fault::Unclaimed) => Some(Broken::new(ServerFault::LosesClaim)),
        Some(Fault::NoConflict) => Some(Broken::new(ServerFault::NoConflict)),
        _ => None,
    }
}

#[test]
fn a_working_cell_without_a_409_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), APP).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options {
            depth: 1,
            budget: 400,
            seed: Some(crate::Seed::KeptGrid(Fault::NoConflict)),
            ..Options::default()
        },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "unknown", "{}", claim.detail());
    assert!(serde_json::to_string(claim).unwrap().contains("no retry answered 409"));
}

#[test]
fn worked_loss_cells_check_answers_and_refusals() {
    fixture(APP, |plans, path| {
        for interruption in [Interruption::Disconnect, Interruption::Relaunch] {
            let report =
                cell::run(plans, 0, path, Cell(Point::Worked, interruption), &mut World::new(None))
                    .unwrap();
            assert!(report.fault.is_none(), "{:?}", report.fault);
            let trace = report.trace.join("\n");
            assert!(trace.contains("status: 200") && trace.contains("status: 422"), "{trace}");
        }
    });
}

pub(super) fn pump(window: &mut engine::Window) {
    if window.test.seed == Some(Fault::Cancelled)
        && !window.work.pending.is_empty()
        && !window.test.injected.replace(true)
    {
        window.work.retired.extend(std::mem::take(&mut window.work.pending));
    }
}

#[test]
fn a_cancelled_release_can_still_reach_the_server() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), APP).unwrap();
    let receipt = crate::verify(
        dir.path(),
        &Options {
            depth: 1,
            budget: 400,
            seed: Some(crate::Seed::KeptGrid(Fault::Cancelled)),
            ..Options::default()
        },
        exact_session::built_carrier(),
        None,
    )
    .unwrap();
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{} {:?}", claim.detail(), claim.outcome());
}

const STOCK_APP: &str = r#"type Stock = { left: number }
source stock() -> Stock:
  url "https://shop.example/stock"
source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
component App:
  resource stock = stock() as shape Stock else empty()
  mutation bought as shape string keep 5m
  action buy:
    if current(stock) && stock.left > 0:
      send bought = buy()
  view:
    column:
      button "Buy" press=buy disabled=(!current(stock) || stock.left <= 0)
      if failed(stock):
        text "Stock unavailable."
      text (operation(bought)?.state ?? "")
"#;
const STOCK_TEST: &str = r#"test "stock permits buying":
  answer fetch "https://shop.example/stock" with 200 {"left":1}
  answer fetch "https://shop.example/orders/" with 200 "order"
  tap "Buy"
"#;

fn authored_receipt(source: &str, tests: Option<&str>, seed: Option<Fault>) -> crate::api::Receipt {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    if let Some(tests) = tests {
        std::fs::write(dir.path().join("app.test.contract"), tests).unwrap();
    }
    crate::verify(
        dir.path(),
        &Options {
            depth: 1,
            budget: 400,
            seed: seed.map(crate::Seed::KeptGrid),
            ..Options::default()
        },
        exact_session::built_carrier(),
        None,
    )
    .unwrap()
}

#[test]
fn authored_stock_answer_starts_the_grid() {
    let receipt = authored_receipt(STOCK_APP, Some(STOCK_TEST), None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
    let evidence = serde_json::to_string(claim).unwrap();
    for wanted in [
        "starts",
        "stock permits buying",
        "app.test.contract line 1",
        "reads",
        "source and arguments",
    ] {
        assert!(evidence.contains(wanted), "{evidence}");
    }
}

#[test]
fn authored_grid_still_refutes_a_seeded_then_without_an_answer() {
    let receipt = authored_receipt(STOCK_APP, Some(STOCK_TEST), Some(Fault::ThenLost));
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "false", "{claim:?}");
    assert!(claim.detail().contains("statement 4:"), "{claim:?}");
}

#[test]
fn authored_grid_names_an_unreplayable_clock_step() {
    let tests = STOCK_TEST.replace("  tap", "  clock +1\n  tap");
    let receipt = authored_receipt(STOCK_APP, Some(&tests), None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "unknown", "{claim:?}");
    let evidence = serde_json::to_string(claim).unwrap();
    assert!(evidence.contains("Clock") && evidence.contains("line 4"), "{evidence}");
}

#[test]
fn authored_grid_uses_the_first_passing_test_that_sends() {
    let tests = format!("test \"only reads\":\n  answer fetch \"https://shop.example/stock\" with 200 {{\"left\":1}}\n  expect state stock.left == 1\n\n{STOCK_TEST}");
    let receipt = authored_receipt(STOCK_APP, Some(&tests), None);
    assert_eq!(receipt.properties()[0].verdict(), "held");
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
    let evidence = serde_json::to_string(claim).unwrap();
    assert!(evidence.contains("stock permits buying") && evidence.contains("line 5"), "{evidence}");
}

#[test]
fn authored_grid_without_tests_tells_the_author_what_to_add() {
    let receipt = authored_receipt(STOCK_APP, None, None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "unknown", "{claim:?}");
    assert!(
        serde_json::to_string(claim)
            .unwrap()
            .contains("add an authored test that presses to send bought"),
        "{claim:?}"
    );
}

fn addressed_shop() -> String {
    STOCK_APP.replace("  resource stock", "  state address = \"\" persist\n  action edit(v: string):\n    address = v\n  resource stock")
        .replace("if current(stock)", "if address == \"street\" && current(stock)")
        .replace("    column:", "    column:\n      input aria-label=\"Address\" value=address input=edit testId=\"address\"")
}

fn addressed_test() -> String {
    STOCK_TEST
        .replacen("  answer fetch", "  stored address \"old\"\n  answer fetch", 1)
        .replace("  tap", "  type \"address\" \"street\"\n  tap")
}

#[test]
fn authored_grid_replays_stored_and_typed_inputs() {
    let receipt = authored_receipt(&addressed_shop(), Some(&addressed_test()), None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
}

#[test]
fn authored_grid_keeps_the_walks_sending_path() {
    let receipt =
        authored_receipt(APP, Some("test \"walk wins\":\n  clock +1\n  tap \"buy\"\n"), None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
    assert!(!serde_json::to_string(claim).unwrap().contains("starts at test"));
}

fn with_authored_prefix(check: impl FnOnce(&mut prefix::Prefix, &engine::Plans, &mut World)) {
    use exact_session::test_driver::TestApp;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.contract");
    std::fs::write(&file, addressed_shop()).unwrap();
    let compiled = Compiled::new(&file).unwrap();
    let core = CoreEngine::compiled_for_verification(&compiled, crate::SESSION).unwrap();
    let plans = engine::Plans::new(&core).unwrap();
    let projection = urls::Projection::new(compiled.plan()).unwrap();
    let journal = Journal::default();
    let ctx = Context::new("", &journal, &projection, compiled.plan());
    let carrier = exact_session::built_carrier();
    let app = TestApp::new(dir.path(), &carrier);
    let test = contract::tests(&addressed_test()).unwrap().remove(0);
    let (run, _) = app.authored(&test).unwrap();
    assert!(
        run.unknown.is_none() && run.failures.is_empty() && run.assertions.is_empty(),
        "{run:?}"
    );
    let stop = prefix::sending(&test, &run, "bought").unwrap();
    let mut world = World::new(None);
    let (mut prefix, _) =
        prefix::Prefix::new(&test, stop, &run, app, &plans, &ctx, &mut world, "bought").unwrap();
    check(&mut prefix, &plans, &mut world);
}

#[test]
fn authored_grid_refuses_prefix_state_and_turn_drift() {
    with_authored_prefix(|prefix, plans, world| {
        let original = prefix.state.clone();
        prefix.state[0] = "\"different\"".into();
        let mut window =
            plans.window(false, exact_kept_store::Memory::new(17), 701, engine::EPOCH).unwrap();
        assert!(prefix.replay(&mut window, world).err().unwrap().contains("state differs"));
        prefix.state = original;
        prefix.turns.swap(0, 1);
        let mut window =
            plans.window(false, exact_kept_store::Memory::new(17), 701, engine::EPOCH).unwrap();
        assert!(prefix.replay(&mut window, world).is_err());
    });
}

#[test]
fn authored_grid_repeated_reads_match_source_and_arguments() {
    with_authored_prefix(|prefix, plans, world| {
        for mismatch in [None, Some("source"), Some("args")] {
            let source = prefix.reads[0].source.clone();
            let args = prefix.reads[0].args.clone();
            match mismatch {
                Some("source") => prefix.reads[0].source = "different".into(),
                Some("args") => prefix.reads[0].args = vec![Value::Number(1.)],
                _ => {}
            }
            let mut window =
                plans.window(false, exact_kept_store::Memory::new(17), 703, engine::EPOCH).unwrap();
            prefix
                .reopen(
                    &mut window,
                    world,
                    std::sync::Arc::new(exact_session::test_driver::Settings::default()),
                )
                .unwrap();
            assert_eq!(
                window.core.resource_is_current("stock"),
                mismatch.is_none(),
                "{mismatch:?}"
            );
            prefix.reads[0].source = source;
            prefix.reads[0].args = args;
        }
    });
}

#[test]
fn authored_grid_skips_a_test_that_sends_but_fails() {
    let failed = STOCK_TEST
        .replace("stock permits buying", "failed purchase")
        .replace("  tap \"Buy\"", "  tap \"Buy\"\n  expect state stock.left == 0");
    let receipt = authored_receipt(STOCK_APP, Some(&format!("{failed}\n{STOCK_TEST}")), None);
    assert_eq!(receipt.properties()[0].verdict(), "false");
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
    assert!(serde_json::to_string(claim).unwrap().contains("stock permits buying"));
}

#[test]
fn authored_grid_withholds_new_read_arguments_without_refuting_the_order() {
    let source = STOCK_APP.replace("source stock()", "source stock(version: number)")
        .replace("https://shop.example/stock\"", "https://shop.example/stock/{version}\"")
        .replace("  resource stock = stock()", "  state version = 0 persist\n  action changed:\n    version = version + 1\n  resource stock = stock(version)")
        .replace("mutation bought as shape string keep 5m", "mutation bought as shape string keep 5m\n    then changed");
    let receipt = authored_receipt(&source, Some(STOCK_TEST), None);
    let claim = receipt.kept_claim("bought").unwrap();
    assert_eq!(claim.verdict(), "held", "{claim:?}");
}
