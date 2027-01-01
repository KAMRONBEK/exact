use super::*;
use crate::http_tests::{assert_once, caught_fault, Server, WAIT};
use exact_library_session::{network::Network, AnswerValue, Carrier, Library};
use exact_service_http::{HopError, NetErrorKind, OnHopEvent};

#[derive(Clone, Copy)]
enum Fault {
    None,
    ReadMark,
    Unsent,
}

struct Observed {
    inner: Arc<dyn AsyncHttpClient>,
    requests: mpsc::Sender<HopRequest>,
    failures: mpsc::Sender<HopError>,
    fault: Fault,
}

impl AsyncHttpClient for Observed {
    fn start(&self, id: u64, mut req: HopRequest, done: OnHopEvent) {
        if matches!(self.fault, Fault::ReadMark) {
            req.writes = false;
        }
        self.requests.send(req.clone()).unwrap();
        let failures = self.failures.clone();
        let fault = self.fault;
        self.inner.start(
            id,
            req,
            Arc::new(move |mut event| {
                if let HopEvent::Failed(error) = &mut event {
                    if matches!(fault, Fault::Unsent) {
                        error.kind = NetErrorKind::Unsent;
                    }
                    let _ = failures.send(error.clone());
                }
                done(event);
            }),
        );
    }
    fn read_next(&self, id: u64) {
        self.inner.read_next(id);
    }
    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        self.inner.push_body(id, bytes, eof);
    }
    fn cancel(&self, id: u64) {
        self.inner.cancel(id);
    }
}

#[derive(Default)]
struct Fetch;
impl exact_app::__private::App for Fetch {
    fn call(
        self: std::rc::Rc<Self>,
        _: &str,
        args: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        use exact_app::__private::Value;
        Box::pin(async move {
            let [Value::Text(method), Value::Text(url), Value::Text(body), Value::Text(over)] =
                args.as_slice()
            else {
                panic!("request arguments")
            };
            let mut req = exact_app::http::request(method, url).body(body.as_bytes());
            if !over.is_empty() {
                req = req.header("X-HTTP-Method-Override", over);
            }
            let outcome = match req.send().await {
                Ok(reply) => format!("HTTP {}", reply.status),
                Err(error) => format!("{:?}", error.kind()),
            };
            Ok(Value::Text(outcome).into())
        })
    }
}

fn ask(
    carrier: &Carrier,
    method: &str,
    url: String,
    body: &str,
    over: &str,
) -> mpsc::Receiver<exact_library_session::Answer> {
    let args = [method.to_owned(), url, body.to_owned(), over.to_owned()]
        .into_iter()
        .map(|value| exact_plan::Value::from(value.as_str()))
        .collect();
    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "fetch",
        exact_plan::Value::list(args).to_bytes(),
        Vec::new(),
        move |answer| {
            let _ = tx.send(answer);
        },
    );
    rx
}

fn outcome(rx: mpsc::Receiver<exact_library_session::Answer>) -> String {
    let AnswerValue::Bytes(bytes) = rx.recv_timeout(WAIT).unwrap().unwrap() else {
        panic!("expected bytes")
    };
    exact_plan::Value::from_bytes(&bytes)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn exercise(method: HttpMethod, body: &str, over: &str, fault: Fault) {
    let server = Server::open();
    let (requests, marked) = mpsc::channel();
    let (failures, failed) = mpsc::channel();
    let client: Arc<dyn AsyncHttpClient> = Arc::new(Observed {
        inner: open_default(),
        requests,
        failures,
        fault,
    });
    let (tx, rx) = mpsc::channel();
    start_buffered(
        &client,
        100,
        hop_req(server.url("/warm"), server.at.port(), HttpMethod::Get),
        move |reply| tx.send(reply).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap().unwrap().status, 200);
    assert!(!marked.recv_timeout(WAIT).unwrap().writes);
    let (tx, rx) = mpsc::channel();
    start_buffered(
        &client,
        101,
        hop_req(server.url("/probe"), server.at.port(), HttpMethod::Get),
        move |reply| tx.send(reply).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap().unwrap().status, 200);
    assert!(!marked.recv_timeout(WAIT).unwrap().writes);
    server.assert_kept("/warm", "/probe");
    assert_eq!(server.connections(), 1);

    let chosen = client.clone();
    let (make, closes) = Network::new(
        &format!("net.fetch http://{}", server.at),
        Arc::new(move || Ok(chosen.clone())),
    )
    .unwrap();
    // A caught fault drops the carrier without waiting for its thread, which still reads the table.
    let table = Box::leak(Box::new(exact_app::__private::library::<Fetch>(
        exact_app::__private::exports(&["fetch"]),
        &[],
    )));
    let library = unsafe { Library::new(table) }.unwrap();
    let carrier = Carrier::start(library, make);
    let answer = ask(&carrier, method.as_str(), server.url("/drop"), body, over);
    assert!(
        marked.recv_timeout(WAIT).unwrap().writes,
        "production lost the write mark"
    );
    let outcome = outcome(answer);
    assert!(
        !outcome.starts_with("HTTP"),
        "lost write reports success: {outcome}"
    );
    let error = failed.recv_timeout(WAIT).unwrap();
    assert_ne!(
        error.kind,
        NetErrorKind::Unsent,
        "a server received the write: {error:?}"
    );
    assert_ne!(outcome, "Unsent");

    assert_once(&server, method.as_str(), body.as_bytes());
    // Non-idempotent methods open a new connection too; the host forces it for other writes.
    // https://libsoup.gnome.org/libsoup-3.0/flags.MessageFlags.html
    #[cfg(target_os = "linux")]
    assert_eq!(server.connections(), 2);
    #[cfg(target_os = "windows")]
    server.assert_reused();
    carrier.close();
    drop(closes);
}

#[test]
fn compiled_app_writes_reach_the_server_once() {
    for (method, over) in [
        (HttpMethod::Post, ""),
        (HttpMethod::Put, ""),
        (HttpMethod::Delete, ""),
        (HttpMethod::Patch, ""),
        (HttpMethod::Get, "POST"),
    ] {
        for body in ["", "write"] {
            exercise(method, body, over, Fault::None);
        }
    }
}

#[test]
fn a_repeat_allowed_by_the_owner_mark_is_caught() {
    for (method, over) in [
        (HttpMethod::Put, ""),
        (HttpMethod::Patch, ""),
        (HttpMethod::Get, "POST"),
    ] {
        caught_fault(&format!("lost write mark {method:?}"), || {
            exercise(method, "write", over, Fault::ReadMark)
        });
    }
    caught_fault("lost write is unsent", || {
        exercise(HttpMethod::Post, "write", "", Fault::Unsent)
    });
}
