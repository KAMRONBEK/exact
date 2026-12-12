//! A resource over a list (LLP 1017.000 P4c, amended 2026-11-04): one
//! request for each element, keyed as a `for` row is. An element that joins
//! starts its request; one that leaves lets only its own request go; the
//! others go on. The resource reads its answers in the list's order, pending
//! or failed when any element's request is. A rendered page's checkpoint holds
//! each element's answer, and an element that a boot from the page makes takes
//! the answer at its arguments (LLP 1048.000 D6).
use super::boxed;
use exact_kernel::Kernel;
use exact_plan::{Plan, Value};
use exact_runner::{
    Answer, Checkpoint, DataError, DataSource, InFlight, Message, Outcome, Overlaid, Request,
    Response, Runner, RunnerError, Store, Write,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn runner_owned_sources_cannot_be_list_resources() {
    for (source, field) in [
        ("exactSurface(\"board\")", "count: number"),
        ("exactTransport()", "state: string"),
        ("exactMIDI()", "state: string"),
    ] {
        let error = contract::compile(&format!(
            "shape Fact\n  {field}\ncomponent App\n  state xs = [1]\n  resource facts = {source} for x in xs as shape Fact\n  view\n    text facts.length.toString()\n"
        ))
        .unwrap_err();
        assert_eq!(error.id, "lower-resource-for-source", "{source}: {error}");
    }
}

const SOURCE: &str = r##"shape Got
  phase: string
component App
  state urls: string[] = ["a", "b", "c"]
  resource got = receive(u, "callback") for u in urls as shape Got
  action add(u: string)
    urls = urls.concat([u])
  action drop(u: string)
    urls = urls.filter(x => x != u)
  derive phases = got.map(g => g.phase).join(",")
  derive waiting = pending(got)
  derive broken = failed(got)
  view
    text phases
"##;

/// `receive(u, what)` waits for a GET of `https://example.test/<u>`, and its
/// reply's body is the phase; a 500 fails it. `b`'s reads the store's
/// `token` as it asks, and `c`'s draws randomness, which reads nothing the
/// store holds (LLP 1069.005 D2). `stamp()` writes `token` and answers at once. What the
/// runner let go is heard as the requests still in flight.
#[derive(Default, Clone)]
struct Receiver {
    asked: Rc<RefCell<Vec<String>>>,
    in_flight: Rc<RefCell<Vec<String>>>,
    not_ready: Rc<Cell<bool>>,
}

impl DataSource for Receiver {
    fn ready(&self) -> bool {
        !self.not_ready.get()
    }

    fn grants(&self) -> &str {
        "secret.keep token\n"
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if source == "stamp" {
            self.asked.borrow_mut().push(source.into());
            store.set("token", "ada").unwrap();
            return Ok(Answer::Now(Value::str("stamped")));
        }
        assert_eq!(source, "receive");
        assert_eq!(
            args[1],
            Value::str("callback"),
            "the other arguments as written"
        );
        let u = args[0].as_str().unwrap().to_string();
        if u == "b" {
            let _ = store.get("token");
        } else if u == "c" {
            store.observe_entropy();
        }
        self.asked.borrow_mut().push(u.clone());
        Ok(Answer::Later(Request::get(&format!(
            "https://example.test/{u}"
        ))))
    }

    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if let Outcome::Failed { message, .. } = &outcome {
            return Err(DataError::Unavailable(message.clone()));
        }
        let Outcome::Response(r) = outcome else {
            return Err(DataError::Unavailable("no reply".into()));
        };
        if r.status != 200 {
            return Err(DataError::Unavailable("the callback failed".into()));
        }
        let phase = String::from_utf8(r.body).unwrap();
        Ok(Answer::Now(Value::record(vec![Value::str(&phase)])))
    }

    fn forgotten(&mut self, _: &Store, in_flight: &[InFlight<'_>]) {
        *self.in_flight.borrow_mut() = in_flight
            .iter()
            .map(|f| f.args[0].as_str().unwrap().to_string())
            .collect();
    }
}

fn reply(status: u16, body: &str) -> Outcome {
    Outcome::Response(Response {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    })
}

/// The tickets the host was handed, by element.
fn asked(r: &mut Runner<Receiver>) -> Vec<(String, u64)> {
    (r.take_requests().iter())
        .map(|o| {
            (
                o.request.url.rsplit('/').next().unwrap().to_string(),
                o.ticket,
            )
        })
        .collect()
}

fn text(r: &Runner<Receiver>, derive: &str) -> String {
    match r.derive(derive) {
        Some(Value::Bool(b)) => b.to_string(),
        Some(v) => v.as_str().unwrap().to_string(),
        None => "?".into(),
    }
}

#[test]
fn each_element_has_its_own_request_and_only_a_leaving_one_lets_go() {
    let source = Receiver::default();
    let (asks, in_flight) = (source.asked.clone(), source.in_flight.clone());
    let plan = contract::compile(SOURCE).unwrap();
    let mut r = Runner::boot(
        plan,
        source,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let mut tickets = asked(&mut r);
    assert_eq!(
        tickets.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    assert_eq!(
        text(&r, "phases"),
        ",,",
        "each element shows its shape's zero"
    );
    assert_eq!(text(&r, "waiting"), "true");
    assert_eq!(r.pending().len(), 3, "three wait at once");

    r.act("add", vec![Value::str("d")]).unwrap();
    tickets.extend(asked(&mut r));
    assert_eq!(
        *asks.borrow(),
        ["a", "b", "c", "d"],
        "a joining element alone is asked"
    );
    assert_eq!(r.pending().len(), 4, "four wait at once");

    let ticket = |name: &str| tickets.iter().find(|t| t.0 == name).unwrap().1;
    r.fulfill(ticket("b"), reply(200, "received")).unwrap();
    assert_eq!(text(&r, "phases"), ",received,,");
    assert_eq!(text(&r, "waiting"), "true", "the others still wait");

    r.act("drop", vec![Value::str("a")]).unwrap();
    assert!(asked(&mut r).is_empty(), "nobody is asked again");
    assert_eq!(
        *in_flight.borrow(),
        ["c", "d"],
        "only `a`'s request is let go"
    );
    assert_eq!(text(&r, "phases"), "received,,");
    assert_eq!(
        r.fulfill(ticket("a"), reply(200, "late")).unwrap(),
        None,
        "a let-go reply lands nowhere"
    );

    r.fulfill(ticket("c"), reply(500, "")).unwrap();
    assert_eq!(
        text(&r, "broken"),
        "true",
        "an element's failure fails the list"
    );
    r.fulfill(ticket("d"), reply(200, "received")).unwrap();
    assert_eq!(text(&r, "phases"), "received,,received");
    assert_eq!(text(&r, "waiting"), "false");

    r.act("drop", vec![Value::str("c")]).unwrap();
    assert_eq!(text(&r, "broken"), "false", "the failed element left");
    r.act("add", vec![Value::str("a")]).unwrap();
    assert_eq!(
        asked(&mut r)
            .iter()
            .map(|t| t.0.as_str())
            .collect::<Vec<_>>(),
        ["a"],
        "a returning element asks again"
    );
    assert_eq!(text(&r, "phases"), "received,received,");
}

/// `listen(u)` streams the events of `https://example.test/<u>`, each one's
/// data its value.
struct Listener;

impl DataSource for Listener {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, _: &mut Store, _: &str, args: &[Value]) -> Result<Answer, DataError> {
        let u = args[0].as_str().unwrap();
        Ok(Answer::stream(Request::get(&format!(
            "https://example.test/{u}"
        ))))
    }

    fn parse(
        &mut self,
        _: &mut Store,
        source: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        match outcome {
            Outcome::Message(m) => Ok(Answer::Now(Value::str(&m.data))),
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }
}

/// A rendered page's checkpoint holds each answered element's answer under
/// its list's name, and lists as open each one whose stream is (LLP 1048.000
/// D6).
#[test]
fn a_render_s_checkpoint_holds_each_answered_element_and_lists_its_open_streams() {
    let plan = contract::compile(
        "component App\n  state urls: string[] = [\"a\", \"b\"]\n  resource heard = listen(u) for u in urls as shape string\n  view\n    text heard.join(\",\")\n",
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        Listener,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let tickets: Vec<u64> = r.take_requests().iter().map(|o| o.ticket).collect();
    assert_eq!(tickets.len(), 2);
    let message = |data: &str| {
        Outcome::Message(Message {
            data: data.into(),
            ..Message::default()
        })
    };
    let held = |r: &Runner<Listener>| {
        let checkpoint = r.document_checkpoint("/");
        let answers: Vec<(String, String)> = (checkpoint.answers.iter())
            .map(|(name, _, args, value)| {
                assert_eq!(
                    (name.as_str(), args.len()),
                    ("heard", 1),
                    "an element's answer, never the list's own"
                );
                (
                    args[0].as_str().unwrap().into(),
                    value.as_str().unwrap().into(),
                )
            })
            .collect();
        (answers, checkpoint.pending, checkpoint.open)
    };
    r.fulfill(tickets[1], message("second")).unwrap();
    assert_eq!(
        held(&r),
        (
            vec![("b".into(), "second".into())],
            vec!["heard".into()],
            vec![0]
        )
    );
    r.fulfill(tickets[0], message("first")).unwrap();
    assert_eq!(
        held(&r),
        (
            vec![("a".into(), "first".into()), ("b".into(), "second".into())],
            vec![],
            vec![0, 1]
        )
    );
}

/// The checkpoint of a page whose elements answered, each `phase-<u>`.
fn rendered(plan: &Plan) -> Checkpoint {
    let mut r = Runner::boot(
        plan.clone(),
        Receiver::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for (u, ticket) in asked(&mut r) {
        r.fulfill(ticket, reply(200, &format!("phase-{u}")))
            .unwrap();
    }
    r.document_checkpoint("/")
}

/// A boot from `checkpoint` on a device whose store holds `store`.
fn boot(
    plan: &Plan,
    source: Receiver,
    checkpoint: &Checkpoint,
    store: &[(&str, &str)],
) -> Runner<Receiver> {
    Runner::boot_checkpoint(
        plan.clone(),
        source,
        Kernel::with_monospace(),
        checkpoint,
        (store.iter())
            .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
            .collect(),
        Default::default(),
        Default::default(),
        "/",
    )
    .unwrap()
}

/// A boot from a rendered page gives each element it makes the page's answer
/// at its arguments, an answer it already has (LLP 1048.000 D6): the list
/// shows as the page did, and nothing is asked. An element that joins later
/// asks, as any joining element does, even one the page had an answer for.
#[test]
fn a_list_s_elements_take_the_page_s_answers_and_ask_nothing() {
    let plan = contract::compile(SOURCE).unwrap();
    let mut checkpoint = rendered(&plan);
    let elements: Vec<&str> = (checkpoint.answers.iter())
        .map(|(name, _, args, _)| {
            assert_eq!(
                (name.as_str(), args.len()),
                ("got", 2),
                "an element's answer, never the list's own"
            );
            args[0].as_str().unwrap()
        })
        .collect();
    assert_eq!(elements, ["a", "b", "c"]);
    assert_eq!(
        checkpoint.readers,
        [1],
        "`b`'s answer read the store, `c`'s drew"
    );
    let mut d = checkpoint.answers[0].clone();
    d.2[0] = Value::str("d");
    checkpoint.answers.push(d);
    let source = Receiver::default();
    let mut r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert!(asked(&mut r).is_empty(), "{:?}", source.asked.borrow());
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,phase-c");
    assert_eq!(text(&r, "waiting"), "false");
    assert!(r
        .journal()
        .any(|l| l.contains("checkpoint: 3 of 4 answers taken")));
    r.act("add", vec![Value::str("d")]).unwrap();
    assert_eq!(*source.asked.borrow(), ["d"]);
}

/// An element finds its answer wherever the page wrote it, and one with no
/// answer that still fits, or none under its source, asks.
#[test]
fn an_element_without_a_fitting_answer_asks_and_the_others_find_theirs() {
    let plan = contract::compile(SOURCE).unwrap();
    let mut checkpoint = rendered(&plan);
    checkpoint.answers.swap(0, 2);
    checkpoint.answers[1].3 = Value::str("not a Got");
    let source = Receiver::default();
    let r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert_eq!(*source.asked.borrow(), ["b"]);
    assert_eq!(text(&r, "phases"), "phase-a,,phase-c");

    let mut checkpoint = rendered(&plan);
    checkpoint.answers[2].1 = "other".into(); // `c`'s
    let source = Receiver::default();
    let r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert_eq!(*source.asked.borrow(), ["c"]);
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,");
}

/// Only an element whose stream was open is asked again, its answer showing
/// meanwhile: now when its source can answer, as the launch's own ask, not a
/// refresh (LLP 1162.000 D1), else at `data_ready`, when a fresh answer that
/// differs is journaled as the page's.
#[test]
fn only_an_element_whose_stream_was_open_is_asked_again() {
    let plan = contract::compile(SOURCE).unwrap();
    let checkpoint = Checkpoint {
        open: vec![1], // `b`'s answer
        ..rendered(&plan)
    };
    let source = Receiver::default();
    source.not_ready.set(true);
    let mut r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert!(source.asked.borrow().is_empty());
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,phase-c");
    source.not_ready.set(false);
    r.data_ready().unwrap();
    assert_eq!(*source.asked.borrow(), ["b"]);
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,phase-c");
    // Its stream's first message differs: the first frame showed the page's
    // answer, and the journal says so (LLP 1102 §3.17)
    let requests = r.take_requests();
    r.fulfill(requests[0].ticket, reply(200, "fresh")).unwrap();
    assert_eq!(text(&r, "phases"), "phase-a,fresh,phase-c");
    let journal: Vec<&str> = r.journal().collect();
    assert!(
        journal.iter().any(|l| l.ends_with("got answered differently from the page's answer: the first frame showed the rendered page's value until its source answered")),
        "{journal:?}"
    );

    let source = Receiver::default();
    let mut r = boot(&plan, source.clone(), &checkpoint, &[]);
    let requests = r.take_requests();
    assert_eq!(*source.asked.borrow(), ["b"]);
    assert!(!requests[0].forced, "the launch's own ask");
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,phase-c");
    assert_eq!(text(&r, "waiting"), "true");
    r.fulfill(requests[0].ticket, reply(200, "fresh")).unwrap();
    assert_eq!(text(&r, "phases"), "phase-a,fresh,phase-c");
}

/// An answer that read the store is a store reader's: a device whose store
/// holds the app's own entries, which the render never had, asks it again at
/// boot, showing it meanwhile, and a later store write asks it again.
#[test]
fn an_element_that_read_the_store_is_asked_again_on_a_device_with_its_store_and_after_a_write() {
    let plan = contract::compile(SOURCE).unwrap();
    let checkpoint = rendered(&plan);
    let source = Receiver::default();
    let r = boot(&plan, source.clone(), &checkpoint, &[("token", "ada")]);
    assert_eq!(*source.asked.borrow(), ["b"]);
    assert_eq!(text(&r, "phases"), "phase-a,phase-b,phase-c");

    let source = Receiver::default();
    let mut r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert!(asked(&mut r).is_empty());
    r.store_changed(
        vec![("token".into(), b"ada".to_vec())],
        exact_plan::PersistScope::App,
        None,
    )
    .unwrap();
    assert_eq!(*source.asked.borrow(), ["b"]);

    // A persisted state is the runner's own, which no source reads: the
    // device's store holds no entry the render lacked
    let source = Receiver::default();
    let _r = boot(
        &plan,
        source.clone(),
        &checkpoint,
        &[("exact.state.theme", "dark")],
    );
    assert!(source.asked.borrow().is_empty());
}

/// A store write in the boot's own settlement asks again an element whose page
/// answer read the store, as it asks a declared resource's: the page's answers
/// stand for the store as the boot found it.
#[test]
fn a_store_write_in_the_boot_asks_again_an_element_that_read_the_store() {
    let plan = contract::compile(&SOURCE.replace(
        "  resource got",
        "  resource stamp = stamp() as shape string\n  resource got",
    ))
    .unwrap();
    let mut checkpoint = rendered(&plan);
    // `stamp`'s answer no longer fits: the boot asks it, and it writes the store
    checkpoint.answers[0].3 = Value::Number(7.0);
    let source = Receiver::default();
    let _r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert_eq!(*source.asked.borrow(), ["stamp", "b"]);
}

/// Elements with equal arguments make the same request, so each takes an
/// answer at those arguments: here the render answered one of them and left
/// the other pending, and the boot asks neither.
#[test]
fn elements_with_equal_arguments_take_the_same_answer() {
    let plan = contract::compile(
        "shape Got\n  phase: string\ncomponent App\n  state ids: number[] = [1, 2]\n  resource got = receive(\"a\", \"callback\") for i in ids as shape Got\n  derive phases = got.map(g => g.phase).join(\",\")\n  view\n    text phases\n",
    )
    .unwrap();
    let mut r = Runner::boot(
        plan.clone(),
        Receiver::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let tickets = asked(&mut r);
    assert_eq!(tickets.len(), 2);
    r.fulfill(tickets[0].1, reply(200, "phase-a")).unwrap();
    let checkpoint = r.document_checkpoint("/");
    assert_eq!(checkpoint.answers.len(), 1);
    assert_eq!(checkpoint.pending, ["got"]);
    let source = Receiver::default();
    let mut r = boot(&plan, source.clone(), &checkpoint, &[]);
    assert!(asked(&mut r).is_empty(), "{:?}", source.asked.borrow());
    assert_eq!(text(&r, "phases"), "phase-a,phase-a");
    assert!(r
        .journal()
        .any(|l| l.contains("checkpoint: 1 of 1 answers taken")));
}

/// A row a returning element takes asks anew: the reply to the request its
/// earlier element let go lands nowhere.
#[test]
fn a_taken_row_hears_only_its_own_request() {
    let plan = contract::compile(SOURCE).unwrap();
    let mut r = Runner::boot(
        plan,
        Receiver::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let first = asked(&mut r);
    let rows = r.plan().resources.len();
    r.act("drop", vec![Value::str("a")]).unwrap();
    r.act("add", vec![Value::str("d")]).unwrap();
    let d = asked(&mut r);
    assert_eq!(d.len(), 1);
    assert_eq!(r.plan().resources.len(), rows, "`d` takes `a`'s row");
    assert_eq!(r.fulfill(first[0].1, reply(200, "late")).unwrap(), None);
    assert_eq!(text(&r, "phases"), ",,");
    r.fulfill(d[0].1, reply(200, "received")).unwrap();
    assert_eq!(text(&r, "phases"), ",,received");
}

const WRITES: &str = r#"component App
  state urls: string[] = ["a", "b"]
  state refusing = false
  resource got = look(u) for u in urls as shape string
  resource one = look("z") as shape string
  mutation saved as shape bool refreshes got, one
  action save
    send saved = save()
  action change(next: string[])
    urls = next
  action refuse(next: string[])
    urls = next
    refusing = true
  action reload
    refresh got
  task guard key=(refusing ? 0 / 0 : 1)
    after(100000, reload)
  view
    text got.join(",") + one
"#;

#[derive(Default)]
struct Writer {
    later: bool,
    keep: bool,
    show_landed: bool,
    no_overlay: bool,
    overlaid: Vec<String>,
    upload_parsed: Vec<Vec<Value>>,
}

impl DataSource for Writer {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, _: &mut Store, source: &str, args: &[Value]) -> Result<Answer, DataError> {
        match source {
            "look" if !self.later => Ok(Answer::Now(Value::str("server"))),
            "look" => Ok(Answer::Later(Request::get(&format!(
                "https://example.test/{}",
                args[0].as_str().unwrap()
            )))),
            "save" => Ok(Answer::Later(Request::get("https://example.test/save"))),
            "upload" => Ok(Answer::stream(
                Request::post_json("https://example.test/upload", "{}").upload_progress(),
            )),
            _ => self.query(source, args).map(Answer::Now),
        }
    }

    fn parse(
        &mut self,
        _: &mut Store,
        source: &str,
        args: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        if source == "upload" {
            self.upload_parsed.push(args.to_vec());
        }
        Ok(Answer::Now(if source == "save" {
            Value::Bool(true)
        } else {
            Value::str("fresh")
        }))
    }

    fn overlay(
        &mut self,
        _: &str,
        args: &[Value],
        answer: &Value,
        writes: &[Write<'_>],
    ) -> Result<Option<Overlaid>, DataError> {
        if self.no_overlay {
            return Ok(None);
        }
        self.overlaid.push(args[0].as_str().unwrap().into());
        let keep: Vec<_> = writes
            .iter()
            .filter(|w| self.keep && args[0].as_str() == Some("b") && w.answered)
            .map(|w| w.id)
            .collect();
        Ok(Some(Overlaid {
            value: if self.show_landed || !keep.is_empty() || writes.iter().any(|w| !w.answered) {
                Value::str("writing")
            } else {
                answer.clone()
            },
            keep,
        }))
    }
}

fn writer() -> Runner<Writer> {
    Runner::boot(
        contract::compile(WRITES).unwrap(),
        Writer::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn change(r: &mut Runner<Writer>, urls: &[&str]) {
    r.act(
        "change",
        vec![Value::list(urls.iter().map(|u| Value::str(u)).collect())],
    )
    .unwrap();
}

/// The page's answers as "name argument answer", sorted: a list's are its
/// elements', and none is an overlay.
fn page_answers(r: &Runner<Writer>) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let mut answers: Vec<_> = (r.document_checkpoint("/").answers.iter())
        .map(|(name, _, args, value)| format!("{name} {} {}", text(&args[0]), text(value)))
        .collect();
    answers.sort();
    answers
}

#[test]
fn writes_overlay_each_member_and_retire_after_refresh() {
    let mut r = writer();
    let answer = Value::list(vec![Value::str("server"); 2]);
    for show_landed in [false, true, false] {
        r.data().show_landed = show_landed;
        r.data().overlaid.clear();
        r.act("save", vec![]).unwrap();
        let requests = r.take_requests();
        assert_eq!(requests.len(), 1, "a send asks no resource again");
        assert_eq!(
            r.shown_resource("got"),
            Some(&Value::list(vec![Value::str("writing"); 2]))
        );
        assert_eq!(r.shown_resource("one"), Some(&Value::str("writing")));
        assert_eq!(r.resource("got"), Some(&answer));
        assert_eq!(r.resource("one"), Some(&Value::str("server")));
        let server = ["got a server", "got b server", "one z server"];
        assert_eq!(page_answers(&r), server);
        assert!(r.carry().resources.is_empty());
        let mut overlaid = r.data().overlaid.clone();
        overlaid.sort();
        assert_eq!(overlaid, ["a", "b", "z"]);
        r.fulfill(requests[0].ticket, reply(200, "")).unwrap();
        let shown = if show_landed { "writing" } else { "server" };
        assert_eq!(
            r.shown_resource("got"),
            Some(&Value::list(vec![Value::str(shown); 2]))
        );
        assert!(r.writes().is_empty(), "all refreshed members answered");
        assert_eq!(r.resource("got"), Some(&answer));
        assert_eq!(page_answers(&r), server);
        assert_eq!(r.carry().resources[0].3, answer);
    }
}

#[test]
fn an_upload_ending_at_a_new_context_keeps_a_write_that_landed_in_flight() {
    let app = r#"component App
  state ctx = 0
  resource sent = upload("a") with ctx as shape string else empty()
  mutation saved as shape bool refreshes sent
  action bump
    ctx = ctx + 1
  action save
    send saved = save()
  view
    text sent
"#;
    let mut r = Runner::boot(
        contract::compile(app).unwrap(),
        Writer::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let upload = r.take_requests()[0].ticket;
    r.fulfill(upload, Outcome::Message(Message::upload_start()))
        .unwrap();
    r.act("bump", vec![]).unwrap();
    r.act("save", vec![]).unwrap();
    let requests = r.take_requests();
    assert_eq!(requests.len(), 1);
    r.fulfill(requests[0].ticket, reply(200, "")).unwrap();
    let landed = r.writes();
    assert!(matches!(landed.as_slice(), [(_, "saved", true)]));
    let landed = landed[0].0;
    assert!(r.take_requests().is_empty());
    r.fulfill(upload, reply(201, "")).unwrap();
    assert_eq!(r.resource("sent"), Some(&Value::str("fresh")));
    assert_eq!(
        r.data().upload_parsed,
        [[Value::str("a"), Value::Number(0.)]]
    );
    assert_eq!(r.writes(), [(landed, "saved", true)]);
}

#[test]
fn repeated_landed_writes_over_a_list_leave_no_records() {
    let mut r = writer();
    r.data().no_overlay = true;
    for _ in 0..3 {
        r.act("save", vec![]).unwrap();
        let send = r.take_requests()[0].ticket;
        r.fulfill(send, reply(200, "")).unwrap();
    }
    assert!(r.writes().is_empty(), "retained writes: {:?}", r.writes());
}

#[test]
fn a_landed_write_waits_for_each_member_until_answered_or_removed() {
    let mut r = writer();
    r.data().later = true;
    r.data().keep = true;
    r.act("save", vec![]).unwrap();
    let send = r.take_requests()[0].ticket;
    change(&mut r, &["b", "a", "c", "b"]);
    let joined = r.take_requests()[0].ticket;
    r.fulfill(joined, reply(200, "")).unwrap();
    let answer = Value::list(
        ["server", "server", "fresh", "server"]
            .map(Value::str)
            .to_vec(),
    );
    assert_eq!(r.resource("got"), Some(&answer));
    assert_eq!(
        page_answers(&r),
        [
            "got a server",
            "got b server",
            "got c fresh",
            "one z server"
        ]
    );
    r.fulfill(send, reply(200, "")).unwrap();
    let requests = r.take_requests();
    assert_eq!(requests.len(), 4);
    for request in requests {
        r.fulfill(request.ticket, reply(200, "")).unwrap();
    }
    assert_eq!(r.writes().len(), 1, "b's overlay keeps the answered write");
    assert!(r.carry().resources.iter().all(|(name, ..)| name != "got"));
    assert_eq!(
        r.shown_resource("got"),
        Some(&Value::list(
            ["writing", "fresh", "fresh", "writing"]
                .map(Value::str)
                .to_vec()
        ))
    );
    change(&mut r, &["b"]);
    let rows = r.plan().resources.len();
    assert!(r
        .act(
            "refuse",
            vec![Value::list(["b", "d"].map(Value::str).to_vec())]
        )
        .is_err());
    assert_eq!(r.writes().len(), 1, "a refused join keeps the write");
    change(&mut r, &["b", "d"]);
    assert_eq!(
        r.plan().resources.len(),
        rows,
        "d takes a departed member's row"
    );
    assert_eq!(
        r.shown_resource("got"),
        Some(&Value::list(vec![Value::str("writing"); 2]))
    );
    let joined = r.take_requests()[0].ticket;
    r.fulfill(joined, reply(200, "")).unwrap();
    assert!(r.act("refuse", vec![Value::list(vec![])]).is_err());
    assert_eq!(r.writes().len(), 1, "a refused removal keeps the write");
    assert_eq!(
        r.shown_resource("got"),
        Some(&Value::list(["writing", "fresh"].map(Value::str).to_vec()))
    );
    change(&mut r, &["d"]);
    assert!(
        r.writes().is_empty(),
        "the last member keeping the write left"
    );

    change(&mut r, &[]);
    r.data().later = false;
    r.act("save", vec![]).unwrap();
    let send = r.take_requests()[0].ticket;
    r.fulfill(send, reply(200, "")).unwrap();
    assert!(r.writes().is_empty(), "an empty list holds no landed write");
}

#[test]
fn inspection_names_a_list_once_and_keeps_its_failure_history() {
    let mut r = Runner::boot(
        contract::compile(SOURCE).unwrap(),
        Receiver::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.measure(true, false);
    for (i, (_, ticket)) in asked(&mut r).into_iter().enumerate() {
        r.advance((i + 1) as f64 * 10.).unwrap();
        r.fulfill(
            ticket,
            Outcome::Failed {
                kind: exact_runner::FailureKind::Network,
                message: format!("{i} failed"),
            },
        )
        .unwrap();
    }
    assert_eq!(r.failed_resources(), [("got", "0 failed")]);
    let counts = r.failure_counts();
    assert_eq!(counts.len(), 1);
    assert_eq!(
        (counts[0].1.count, counts[0].1.first, counts[0].1.last),
        (3, 10., 30.)
    );
    for u in ["a", "b", "c"] {
        r.act("drop", vec![Value::str(u)]).unwrap();
    }
    r.act("add", vec![Value::str("d")]).unwrap();
    let ticket = asked(&mut r)[0].1;
    r.advance(40.).unwrap();
    r.fulfill(
        ticket,
        Outcome::Failed {
            kind: exact_runner::FailureKind::Network,
            message: "d failed".into(),
        },
    )
    .unwrap();
    let state = exact_runner::agent::state(&r);
    // Count before JSON parsing, which silently accepts duplicate object keys.
    assert_eq!(state.matches("\"got\":").count(), 4, "{state}");
    let state: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(state["failed"]["got"], "d failed");
    assert_eq!(
        state["failures"]["got"],
        serde_json::json!({"count":4,"first":10,"last":40})
    );
    assert_eq!(state["resourceStatus"].as_object().unwrap().len(), 1);
}

#[test]
fn list_members_do_not_change_the_plan() {
    let plan = contract::compile(SOURCE).unwrap();
    let encoded = plan.encode();
    let mut r = Runner::boot(
        plan,
        Receiver::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.plan().encode(), encoded);
    r.act("add", vec![Value::str("d")]).unwrap();
    assert_eq!(r.plan().encode(), encoded);
}

/// `listed` reads `ids` from the store. The list uses `first` until `ids` matches `want`.
/// `look` answers each member or starts its request. `keep` waits for the list, then
/// writes `want` so the retry uses the stored `ids`. `save` sends a write that refreshes the list;
/// its reply lands it.
const SHELF: &str = r#"shape Got
  phase: string
shape Shelf
  ids: string[]
component App
  state want = "a"
  state first: string[] = ["old", "old"]
  resource shelf = listed() as shape Shelf
  derive ids = shelf.ids.join(",") == want ? shelf.ids : first
  resource got = look(u) for u in ids as shape Got
  resource kept = keep(want, got.length) as shape string
  mutation saved as shape bool refreshes got
  action save
    send saved = save()
  action show(ids: string, early: string[])
    want = ids
    first = early
  action reload(ids: string, early: string[])
    show(ids, early)
    refresh got
  derive phases = got.map(g => g.phase).join(",")
  view
    text phases
"#;

#[derive(Default)]
struct ShelfCalls {
    looked: Vec<String>,
    discarded: Vec<u64>,
    overlaid: Vec<String>,
    later: Option<&'static str>,
    unready: bool,
}

#[derive(Default)]
struct Shelf(Rc<RefCell<ShelfCalls>>);

impl DataSource for Shelf {
    fn ready(&self) -> bool {
        !self.0.borrow().unready
    }

    fn grants(&self) -> &str {
        "secret.keep ids\n"
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        let value = match source {
            "listed" => {
                let ids = store.get("ids").unwrap_or_default();
                let ids = ids.split(',').filter(|id| !id.is_empty());
                Value::record(vec![Value::list(ids.map(Value::str).collect())])
            }
            "keep" => {
                store.set("ids", args[0].as_str().unwrap()).unwrap();
                Value::str("kept")
            }
            "look" => {
                let id = args[0].as_str().unwrap();
                let mut calls = self.0.borrow_mut();
                calls.looked.push(id.into());
                if calls.later == Some(id) {
                    return Ok(Answer::Later(Request::get(&format!(
                        "https://example.test/{id}"
                    ))));
                }
                match id {
                    "transient" => {
                        let _ = store.get("ids");
                        let mut request = Request::get("https://example.test/transient");
                        request.continuation = Some(1);
                        return Ok(Answer::Later(request));
                    }
                    "drop" => return Ok(Answer::Later(Request::get("https://example.test/drop"))),
                    "live" => {
                        return Ok(Answer::stream(Request::get("https://example.test/live")));
                    }
                    "overrun" => return Err(DataError::Overrun("out of time".into())),
                    _ => Value::record(vec![args[0].clone()]),
                }
            }
            "grow" => {
                let id = args[0].as_str().unwrap().parse::<usize>().unwrap();
                assert!(id < 12, "settlement did not bound the retries");
                store.set("ids", &(id + 1).to_string()).unwrap();
                Value::str("grown")
            }
            "save" => return Ok(Answer::Later(Request::get("https://example.test/save"))),
            _ => return self.query(source, args).map(Answer::Now),
        };
        Ok(Answer::Now(value))
    }

    fn parse(
        &mut self,
        _: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        let value = match (source, outcome) {
            ("save", Outcome::Response(_)) => Value::Bool(true),
            ("look", Outcome::Response(_)) => Value::record(vec![args[0].clone()]),
            ("look", Outcome::Message(message)) => Value::record(vec![Value::str(&message.data)]),
            (_, outcome) => panic!("unexpected {source} outcome: {outcome:?}"),
        };
        Ok(Answer::Now(value))
    }

    fn overlay(
        &mut self,
        _: &str,
        args: &[Value],
        _: &Value,
        writes: &[Write<'_>],
    ) -> Result<Option<Overlaid>, DataError> {
        self.0
            .borrow_mut()
            .overlaid
            .push(args[0].as_str().unwrap().into());
        Ok(writes.iter().any(|w| !w.answered).then(|| Overlaid {
            value: Value::record(vec![Value::str("writing")]),
            keep: Vec::new(),
        }))
    }

    fn discard(&mut self, token: u64) {
        self.0.borrow_mut().discarded.push(token);
    }
}

fn shelf(plan: &str) -> (Runner<Box<dyn DataSource>>, Rc<RefCell<ShelfCalls>>) {
    let source = Shelf::default();
    let calls = source.0.clone();
    (boot_shelf(plan, source), calls)
}

fn boot_shelf(plan: &str, source: Shelf) -> Runner<Box<dyn DataSource>> {
    Runner::boot(
        contract::compile(plan).unwrap(),
        boxed(source),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn phases(r: &Runner<Box<dyn DataSource>>) -> &str {
    r.derive("phases").unwrap().as_str().unwrap()
}

fn show(r: &mut Runner<Box<dyn DataSource>>, action: &str, ids: &str, first: &[&str]) {
    r.act(
        action,
        vec![
            Value::str(ids),
            Value::list(first.iter().copied().map(Value::str).collect()),
        ],
    )
    .unwrap();
}

#[test]
fn a_store_write_in_the_same_commit_that_changes_the_list_rejoins_it() {
    let (mut r, calls) = shelf(SHELF);
    assert_eq!(
        phases(&r),
        "a",
        "the boot's write replaces both copies of `old`"
    );
    show(&mut r, "show", "b,b,a", &["a"]);
    assert_eq!(phases(&r), "b,b,a");
    show(&mut r, "show", "b,c", &["b", "a"]);
    assert_eq!(phases(&r), "b,c");
    show(&mut r, "show", "", &["b", "c"]);
    assert_eq!(phases(&r), "");
    assert_eq!(calls.borrow().looked, ["old", "a", "b", "c"]);
}

#[test]
fn a_landed_write_reaches_a_member_joining_on_a_store_retry() {
    let (mut r, calls) = shelf(SHELF);
    r.act("save", vec![]).unwrap();
    let send = r.take_requests()[0].ticket;
    calls.borrow_mut().later = Some("a");
    r.fulfill(send, reply(200, "")).unwrap();
    let refresh = r.take_requests();
    assert_eq!(refresh.len(), 1);
    assert_eq!(refresh[0].request.url, "https://example.test/a");
    assert_eq!(phases(&r), "writing");
    assert!(matches!(r.writes().as_slice(), [(_, "saved", true)]));

    {
        let mut calls = calls.borrow_mut();
        calls.later = Some("b");
        calls.overlaid.clear();
    }
    show(&mut r, "reload", "a,b", &["a"]);
    assert_eq!(phases(&r), "a,writing");
    assert_eq!(calls.borrow().overlaid, ["a", "b"], "a retires only once");
    let refresh = r.take_requests();
    assert_eq!(refresh.len(), 1);
    assert_eq!(refresh[0].request.url, "https://example.test/b");
    r.fulfill(refresh[0].ticket, reply(200, "")).unwrap();
    assert_eq!(phases(&r), "a,b");
    assert!(r.writes().is_empty());
}

#[test]
fn a_store_retry_keeps_a_returning_stream_and_discards_a_tentative_request() {
    let (mut r, calls) = shelf(&SHELF.replace(r#"["old", "old"]"#, r#"["a"]"#));
    show(&mut r, "show", "live,drop", &["live", "drop"]);
    let requests = r.take_requests();
    let [live, drop] = requests.as_slice() else {
        panic!("two requests");
    };
    let message = |data: &str| {
        Outcome::Message(Message {
            data: data.into(),
            ..Message::default()
        })
    };
    r.fulfill(live.ticket, message("first")).unwrap();
    assert_eq!(phases(&r), "first,");
    assert!(r.is_open_stream(live.ticket));

    // `transient` takes the row boot's `a` left, then the retry leaves it empty again.
    show(&mut r, "show", "live,new", &["transient"]);
    assert_eq!(phases(&r), "first,new");
    assert!(r.take_requests().is_empty());
    assert_eq!(r.pending(), [("got".into(), live.ticket)]);
    assert!(r.is_open_stream(live.ticket));
    assert_eq!(calls.borrow().discarded, [1]);
    assert_eq!(
        calls.borrow().looked,
        ["a", "live", "drop", "transient", "new"]
    );
    assert!(r
        .fulfill(drop.ticket, reply(200, "late"))
        .unwrap()
        .is_none());
    r.fulfill(live.ticket, message("next")).unwrap();
    assert_eq!(phases(&r), "next,new");
}

#[test]
fn a_refused_store_retry_discards_a_tentative_members_continuation() {
    let plan = SHELF.replace(
        "  view\n",
        "  derive guard = 1 / (phases == \"refuse\" ? 0 : 1)\n  view\n",
    );
    let (mut r, calls) = shelf(&plan);
    let result = r.act(
        "show",
        vec![
            Value::str("refuse"),
            Value::list(vec![Value::str("transient")]),
        ],
    );
    assert!(result.is_err());
    assert_eq!(calls.borrow().looked, ["old", "a", "transient", "refuse"]);
    assert_eq!(calls.borrow().discarded, [1]);
    assert!(r.take_requests().is_empty());
    assert_eq!(phases(&r), "a");
}

#[test]
fn a_departed_store_reader_is_not_owed_an_ask_on_a_later_refusal() {
    let (mut r, calls) = shelf(
        r#"shape Shelf
  ids: string[]
shape Got
  phase: string
shape Delivery
  seq: number
component App
  resource shelf = listed() as shape Shelf
  resource delivery = exactDelivery() as shape Delivery
  resource got = look(u) for u in (shelf.ids.length == 0 ? ["transient"] : shelf.ids) as shape Got
  derive phases = got.map(g => g.phase).join(",")
  derive guard = 1 / (1 - delivery.seq)
  view
    text phases + guard.toString()
"#,
    );
    assert_eq!(r.take_requests().len(), 1);
    r.store_changed(
        vec![("ids".into(), b"b".to_vec())],
        exact_plan::PersistScope::App,
        None,
    )
    .unwrap();
    assert_eq!(phases(&r), "b");
    assert_eq!(calls.borrow().looked, ["transient", "b"]);
    assert!(r.pending().is_empty());

    let mut delivery = r.delivery().clone();
    delivery.seq = 1;
    assert!(r.set_delivery(delivery).is_err());
    assert!(!r
        .journal()
        .any(|line| line.contains("the reads a refused commit owed")));
}

#[test]
fn a_member_reusing_a_row_during_activation_does_not_inherit_its_launch_ask() {
    let source = Shelf::default();
    let calls = source.0.clone();
    calls.borrow_mut().unready = true;
    let mut r = boot_shelf(
        r#"shape Shelf
  ids: string[]
shape Got
  phase: string
component App
  resource shelf = listed() as shape Shelf
  derive switching = shelf.ids.join(",") == "switch"
  derive ids = switching ? [] : (shelf.ids.length == 0 ? ["a"] : shelf.ids)
  resource got = look(u) for u in ids as shape Got
  view
    column
      text got.map(g => g.phase).join(",")
      if switching
        Writer()
component Writer
  resource written = keep("overrun") as shape string
  view
    text written
"#,
        source,
    );
    r.adopt_store(vec![("ids".into(), b"switch".to_vec())])
        .unwrap();
    calls.borrow_mut().unready = false;
    // Activation drops `a`, then mounts Writer, whose store write fills the vacated row.
    r.data_ready().unwrap();
    assert_eq!(calls.borrow().looked, ["overrun"]);
    calls.borrow_mut().later = Some("overrun");
    r.advance(r.timer_due_ms().unwrap()).unwrap();
    let requests = r.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].forced, "the new member's re-ask is a refresh");
}

#[test]
fn a_store_retry_refreshes_final_members_once() {
    let (mut r, calls) = shelf(&SHELF.replace(r#"["old", "old"]"#, r#"["a"]"#));
    show(&mut r, "show", "a,live", &["a", "live"]);
    assert!(!r.take_requests()[0].forced);
    show(&mut r, "reload", "a,live,new", &["a", "a", "overrun"]);
    assert_eq!(phases(&r), "a,,new");
    let requests = r.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].forced, "the retry's `live` is refreshed too");
    assert!(
        r.timer_due_ms().is_none(),
        "the unlisted member has no re-ask"
    );
    assert_eq!(
        calls.borrow().looked,
        ["a", "live", "a", "overrun", "live", "new"]
    );
}

#[test]
fn a_store_retry_counts_only_the_page_answers_its_list_takes() {
    let answer = |id: &str| {
        (
            "got".into(),
            "look".into(),
            vec![Value::str(id)],
            Value::record(vec![Value::str(&format!("page-{id}"))]),
        )
    };
    let checkpoint = Checkpoint {
        answers: vec![answer("old"), answer("a")],
        ..Default::default()
    };
    let source = Shelf::default();
    let calls = source.0.clone();
    let r = Runner::boot_checkpoint(
        contract::compile(SHELF).unwrap(),
        boxed(source),
        Kernel::with_monospace(),
        &checkpoint,
        Vec::new(),
        Default::default(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(phases(&r), "page-a");
    assert!(calls.borrow().looked.is_empty());
    assert!(r
        .journal()
        .any(|line| line.contains("checkpoint: 1 of 2 answers taken")));
}

#[test]
fn new_rows_do_not_extend_the_store_retry_bound() {
    let plan = contract::compile(
        "shape Shelf\n  ids: string[]\ncomponent App\n  resource shelf = listed() as shape Shelf\n  resource grown = grow(id) for id in (shelf.ids.length == 0 ? [\"0\"] : shelf.ids) as shape string\n  view\n    text grown.join(\",\")\n",
    )
    .unwrap();
    let result = Runner::boot(
        plan,
        boxed(Shelf::default()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    );
    assert!(
        matches!(result, Err(RunnerError::Cycle)),
        "{:?}",
        result.err()
    );
}
