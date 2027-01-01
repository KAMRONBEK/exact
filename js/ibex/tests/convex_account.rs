//! The guide's Convex apps (docs/site/pages/typescript.md) and `@exact/convex` in an actor. The
//! test is the host and a deployment. It uses the bytecode from the TypeScript compiler's
//! `convex_guide_bytecode` test.
use super::carrier_secrets::Store;
use exact_engine_api::Reply;
use exact_js_api::{CompiledModule, EngineConfig, ExecutionMode};
use exact_js_ibex::actor::sockets::{SocketEvent, SocketMessage, SocketRequest};
use exact_js_ibex::actor::ActorRead;
use exact_js_ibex::{IbexActorRuntime as Actor, IbexAppCarrier as Carrier};
use exact_plan::{builder::PlanBuilder, TypeKind, Value};
use exact_service_http::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

#[path = "convex_pages.rs"]
mod pages;

/// The default of `@convex-dev/auth`.
const TOKEN_SECONDS: u64 = 60;
/// The refresh comes ten seconds before the token expires.
const REFRESH_MS: f64 = 50_000.;
/// How long a sign-in waits for the server's answer.
const SIGN_IN_MS: f64 = 15_000.;

/// What a new connection meets.
enum Network {
    Up,
    /// It fails at once.
    Down,
    /// It neither opens nor fails.
    Silent,
}

/// Which app of the guide runs.
#[derive(Clone, Copy, PartialEq)]
enum App {
    Live,
    Account,
    /// The account whose server answers over HTTP.
    Http,
    Pages,
    Files,
}

/// The HTTP routes of Better Auth, and the file storage of Convex.
#[derive(Default)]
struct BetterAuth {
    storage: pages::Storage,
    offline: Mutex<bool>,
    ended: Mutex<bool>,
    /// What the next exchange answers.
    token: Mutex<String>,
    heard: Mutex<Vec<String>>,
}

impl BetterAuth {
    fn exchanges(&self) -> usize {
        let heard = self.heard.lock().unwrap();
        heard.iter().filter(|path| *path == "convex/token").count()
    }
}

impl exact_js_ibex::JsHttpTransport for BetterAuth {}

impl HttpTransport for BetterAuth {
    fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        if *self.offline.lock().unwrap() {
            return Err("offline".into());
        }
        Ok(vec![IpAddr::from([93, 184, 216, 34])])
    }

    fn open_file(&self, path: &str) -> Result<exact_service_http::upload::AppFile, String> {
        self.storage.open(path)
    }

    fn send_hop(
        &self,
        request: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        if request.url.contains("/api/storage/") {
            return self.storage.take(request);
        }
        let (_, path) = request.url.split_once("/api/auth/").unwrap();
        self.heard.lock().unwrap().push(path.into());
        let bearer = request.headers.iter().any(|(_, v)| v == "Bearer REFRESH");
        let (status, body) = match path {
            "sign-in/email" => {
                let login: Json = serde_json::from_slice(&request.body).unwrap();
                match login["password"] == "a long password" {
                    true => (200, json!({"token": "REFRESH", "user": {"id": "kit"}})),
                    false => (401, json!({"code": "INVALID_EMAIL_OR_PASSWORD"})),
                }
            }
            "convex/token" if !bearer || *self.ended.lock().unwrap() => (401, Json::Null),
            "convex/token" => (200, json!({"token": *self.token.lock().unwrap()})),
            "sign-out" if bearer => {
                *self.ended.lock().unwrap() = true;
                (200, json!({"success": true}))
            }
            other => panic!("{other}"),
        };
        Ok(HttpResponse {
            status,
            headers: vec![],
            body: Box::new(std::io::Cursor::new(body.to_string())),
        })
    }
}

#[derive(Default)]
struct Connection {
    heard: Vec<Json>,
    query_set: u64,
    identity: u64,
    ts: u64,
    signed_in: bool,
    closed: bool,
}

impl Connection {
    fn tokens(&self) -> Vec<&str> {
        let auth = self.heard.iter().filter(|m| m["type"] == "Authenticate");
        auth.filter_map(|m| m["value"].as_str()).collect()
    }

    fn count(&self, kind: &str) -> usize {
        self.heard.iter().filter(|m| m["type"] == kind).count()
    }
}

struct World {
    kind: App,
    actor: Actor,
    app: Carrier,
    http: Arc<BetterAuth>,
    /// Leave the app's HTTP requests without an answer.
    holds_requests: bool,
    store: Arc<Store>,
    now: f64,
    connections: BTreeMap<u64, Connection>,
    issued: Vec<String>,
    network: Network,
    refuses: bool,
    /// Leave a token without an answer.
    ignores_tokens: bool,
    /// Keep the client's request to close, as a lost network does.
    holds_closes: bool,
    session_ended: bool,
    rows: Vec<&'static str>,
    list: pages::List,
    /// The values that the app received, as text.
    seen: Vec<String>,
}

const SIGNED_IN: &str = r#"Record([Bool(true), Str("")])"#;
const OPEN: &str = r#"Record([Bool(true), Number(0.0), Str("")])"#;

fn actor(kind: App) -> Actor {
    let mode = ExecutionMode::StatefulActor;
    let mut actor = Actor::new(EngineConfig::default(), 1, mode, []).unwrap();
    if matches!(kind, App::Http | App::Files) {
        actor.enable_http();
    }
    actor.drive_timers(0.);
    actor
}

fn message(value: &Json) -> SocketEvent {
    SocketEvent::Message(SocketMessage::Text(value.to_string()))
}

fn stamp(ts: u64) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    STANDARD.encode(ts.to_le_bytes())
}

fn token(n: usize) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let part = |value: Json| URL_SAFE_NO_PAD.encode(value.to_string());
    let claims = json!({"sub":"kit","iat":1000,"exp":1000 + TOKEN_SECONDS,"n":n});
    format!(
        "{}.{}.SIGNATURE{n}",
        part(json!({"alg":"none"})),
        part(claims)
    )
}

impl World {
    fn new() -> Self {
        Self::of(App::Account)
    }

    fn of(kind: App) -> Self {
        let file = match kind {
            App::Live => "CONVEX_LIVE",
            App::Account => "CONVEX_ACCOUNT",
            App::Http => "CONVEX_HTTP",
            App::Pages => "CONVEX_PAGES",
            App::Files => "CONVEX_FILES",
        };
        let bytes = std::fs::read(std::env::var_os(file).unwrap()).unwrap();
        assert!(bytes.starts_with(CompiledModule::ACTOR_PROFILE));
        let mut plan = PlanBuilder::new(0, 0);
        let text = plan.primitive(TypeKind::String);
        let bool = plan.primitive(TypeKind::Bool);
        let number = plan.primitive(TypeKind::Number);
        let rows = plan.list(text);
        if matches!(kind, App::Pages | App::Files) {
            pages::declare(&mut plan, kind);
        } else {
            let fields = [("open", bool), ("code", number), ("reason", text)];
            let connection = plan.record("Connection", &fields);
            plan.source("connection", &[], connection);
            plan.source("messages", &[text], rows);
            if kind != App::Account {
                plan.source("send", &[text], text);
            }
            if kind != App::Live {
                let fields = [("signedIn", bool), ("refused", text)];
                let account = plan.record("Account", &fields);
                plan.source("account", &[], account);
                plan.source("resume", &[], bool);
                plan.source("signIn", &[text, text], bool);
                plan.source("signOut", &[], bool);
            }
        }
        let store = Arc::new(Store::default());
        let http = Arc::new(BetterAuth::default());
        let app = Carrier::from_plan(plan.finish().unwrap(), bytes, EngineConfig::default());
        let app = match kind {
            App::Live | App::Pages => app,
            App::Files => app.and_then(|app| app.with_http_transport(http.clone())),
            App::Account => app.and_then(|app| app.with_secret_store(store.clone())),
            App::Http => (app.and_then(|app| app.with_secret_store(store.clone())))
                .and_then(|app| app.with_http_transport(http.clone())),
        }
        .unwrap();
        Self {
            kind,
            http,
            holds_requests: false,
            actor: actor(kind),
            app,
            store,
            now: 0.,
            connections: BTreeMap::new(),
            issued: Vec::new(),
            network: Network::Up,
            refuses: false,
            ignores_tokens: false,
            holds_closes: false,
            session_ended: false,
            rows: vec!["one"],
            list: Default::default(),
            seen: Vec::new(),
        }
    }

    /// End the app, and start it again over the same store.
    fn restart(&mut self) {
        self.actor.begin_shutdown();
        self.connections.clear();
        self.actor = actor(self.kind);
        self.start("account", &[]);
        self.start("resume", &[]);
    }

    fn kept(&self) -> Option<String> {
        let items = self.store.items.lock().unwrap();
        items.get("convex.refresh").cloned()
    }

    fn start(&mut self, name: &str, args: &[&str]) {
        let args = Value::list(args.iter().map(|&arg| Value::str(arg)).collect()).to_bytes();
        let instance = self.actor.instance();
        (self
            .actor
            .start_local_call(&instance, &self.app, name, &args))
        .unwrap();
        self.settle();
    }

    /// Play the deployment, deliver what is due and pull the iterators until nothing moves.
    fn settle(&mut self) {
        loop {
            let requests = self.actor.take_sockets();
            let mut moved = !requests.is_empty();
            for (id, request) in requests {
                self.serve(id, request);
            }
            while !self.holds_requests {
                let Some(request) = self.actor.take_fetch() else {
                    break;
                };
                moved = true;
                let before = self.http.exchanges();
                *self.http.token.lock().unwrap() = token(self.issued.len());
                let reply = request.send(self.http.clone());
                if self.http.exchanges() > before {
                    self.issued.push(token(self.issued.len()));
                }
                self.actor.complete_fetch(reply);
            }
            self.actor.drive_timers(self.now);
            while self.actor.run_timer().is_some() {
                moved = true;
            }
            for (ticket, read) in self.actor.take_reads() {
                moved = true;
                match read {
                    ActorRead::Open => {}
                    ActorRead::Value(bytes) => {
                        (self.seen).push(format!("{:?}", Value::from_bytes(&bytes).unwrap()));
                    }
                    ActorRead::End => continue,
                }
                self.actor.resume_read(&ticket, false);
            }
            for (_, reply) in self.actor.take_replies() {
                moved = true;
                self.seen.push(match reply {
                    Reply::Called(Ok(bytes)) => format!("{:?}", Value::from_bytes(&bytes)),
                    other => format!("{other:?}"),
                });
            }
            if !moved {
                return;
            }
        }
    }

    fn advance(&mut self, ms: f64) {
        let end = self.now + ms;
        while let Some(wait) = self.actor.next_timer_ms().filter(|w| self.now + w <= end) {
            self.now += wait;
            self.settle();
        }
        self.now = end;
        self.settle();
    }

    fn serve(&mut self, id: u64, request: SocketRequest) {
        match request {
            SocketRequest::Open { url, .. } => {
                assert_eq!(url, "wss://a.example.test/api/1.51.0/sync");
                self.connections.insert(id, Connection::default());
                match self.network {
                    Network::Up => {
                        (self.actor).hear_socket(id, SocketEvent::Open(String::new()));
                    }
                    Network::Down => self.close(id, 1006, ""),
                    Network::Silent => {}
                }
            }
            SocketRequest::Close { .. } if self.holds_closes => {}
            SocketRequest::Close { code, .. } => self.close(id, code, ""),
            SocketRequest::Send(SocketMessage::Text(text)) => {
                self.answer(id, serde_json::from_str(&text).unwrap());
            }
            SocketRequest::Send(other) => panic!("{other:?}"),
        }
    }

    fn close(&mut self, id: u64, code: u16, reason: &str) {
        self.connections.get_mut(&id).unwrap().closed = true;
        let reason = reason.into();
        (self.actor).hear_socket(id, SocketEvent::Closed { code, reason });
    }

    fn answer(&mut self, id: u64, m: Json) {
        let c = self.connections.get_mut(&id).unwrap();
        c.heard.push(m.clone());
        match m["type"].as_str().unwrap() {
            "Connect" => {}
            "Authenticate" if self.ignores_tokens => {}
            "Authenticate" => {
                let base = m["baseVersion"].as_u64().unwrap();
                let known = (self.issued.iter()).any(|token| m["value"] == token.as_str());
                if self.refuses || !known {
                    let refusal = json!({"type":"AuthError","error":"No provider matches","baseVersion":base,"authUpdateAttempted":true});
                    self.actor.hear_socket(id, message(&refusal));
                    return;
                }
                c.signed_in = true;
                self.transition(id, None, Some(base + 1));
            }
            "ModifyQuerySet" => {
                let version = m["newVersion"].as_u64();
                self.transition(id, version, None);
            }
            "Mutation" => {
                let args = &m["args"][0];
                let result = match m["udfPath"].as_str().unwrap() {
                    "auth:signInWithUsernamePassword" if args["password"] != "a long password" => {
                        json!({"status":"error","userError":{"error":"INVALID_CREDENTIALS"}})
                    }
                    "auth:signInWithUsernamePassword" => {
                        json!({"status":"complete","tokens":self.issue()})
                    }
                    "auth:refreshSession" if self.session_ended => json!({"kind":"noSession"}),
                    "auth:refreshSession" => json!({"kind":"rotated","tokens":self.issue()}),
                    "auth:signOut" => {
                        self.session_ended = true;
                        Json::Null
                    }
                    "files:generateUploadUrl" => json!(self.http.storage.issue()),
                    "files:save" => {
                        self.rows.push("saved");
                        Json::Null
                    }
                    "messages:send" => {
                        self.rows.push("sent");
                        Json::Null
                    }
                    other => panic!("{other}"),
                };
                let ts = self.connections[&id].ts + 1;
                let reply = json!({"type":"MutationResponse","requestId":m["requestId"],"success":true,"result":result,"ts":stamp(ts),"logLines":[]});
                self.actor.hear_socket(id, message(&reply));
                self.transition(id, None, None);
            }
            other => panic!("{other}"),
        }
    }

    fn issue(&mut self) -> Json {
        let n = self.issued.len();
        self.issued.push(token(n));
        json!({"accessToken": token(n), "refreshToken": format!("REFRESH{n}"), "refreshTokenExpiresAt": 0, "userId": "kit"})
    }

    fn transition(&mut self, id: u64, query_set: Option<u64>, identity: Option<u64>) {
        let anyone = self.kind != App::Account && self.kind != App::Http;
        let c = self.connections.get_mut(&id).unwrap();
        let version =
            |c: &Connection| json!({"querySet":c.query_set,"identity":c.identity,"ts":stamp(c.ts)});
        let start = version(c);
        c.query_set = query_set.unwrap_or(c.query_set);
        c.identity = identity.unwrap_or(c.identity);
        c.ts += 1;
        let changes = (c.heard.iter()).filter_map(|m| m["modifications"].as_array());
        let (added, removed): (Vec<_>, Vec<_>) =
            (changes.flatten()).partition(|change| change["type"] == "Add");
        let queries = (added.into_iter())
            .filter(|_| c.signed_in || anyone)
            .filter(|add| !removed.iter().any(|gone| gone["queryId"] == add["queryId"]))
            .filter_map(|add| match add["udfPath"] == "messages:page" {
                true => self.list.update(id, add),
                false => Some(json!({"type":"QueryUpdated","queryId":add["queryId"],"value":self.rows,"logLines":[],"journal":null})),
            })
            .collect::<Vec<_>>();
        let update = json!({"type":"Transition","startVersion":start,"endVersion":version(c),"modifications":queries});
        self.actor.hear_socket(id, message(&update));
    }

    fn live(&self) -> Vec<u64> {
        let open = self.connections.iter().filter(|(_, c)| !c.closed);
        open.map(|(&id, _)| id).collect()
    }

    fn sign_in(&mut self) -> u64 {
        self.start("signIn", &["kit", "a long password"]);
        let [id] = self.live().try_into().unwrap();
        id
    }

    /// Whether the app received a value with this text since the last question.
    fn saw(&mut self, text: &str) -> bool {
        self.settle();
        let seen = std::mem::take(&mut self.seen).join("\n");
        for token in &self.issued {
            assert!(!seen.contains(token.as_str()), "{seen}");
        }
        assert!(!seen.contains("REFRESH"), "{seen}");
        seen.contains(text)
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_LIVE"]
fn a_convex_list_is_live_and_shows_a_write_before_it_ends() {
    let mut w = World::of(App::Live);
    w.start("connection", &[]);
    assert!(w.connections.is_empty());
    w.start("messages", &["general"]);
    let [id] = w.live().try_into().unwrap();
    assert!(w.saw(r#"List([Str("one")])"#));
    w.start("send", &["general"]);
    let shown = r#"List([Str("one"), Str("sent")])"#;
    assert_eq!(w.seen, [shown, r#"Ok(Str("ok"))"#]);

    w.seen.clear();
    w.close(id, 1012, "Service restart");
    assert!(w.saw("Service restart"));
    w.rows.push("two");
    w.advance(2000.);
    assert_eq!(w.live().len(), 1);
    let seen = w.seen.join("\n");
    assert!(seen.contains(OPEN) && seen.contains("two"), "{seen}");
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_account_replaces_its_token_and_ends() {
    let mut w = World::new();
    w.start("account", &[]);
    w.start("connection", &[]);
    assert!(w.connections.is_empty());
    let id = w.sign_in();
    assert!(w.saw(SIGNED_IN));
    let c = &w.connections[&id];
    assert_eq!(c.heard[0]["type"], "Connect");
    assert_eq!(c.tokens(), [&w.issued[0]]);
    w.start("messages", &["general"]);
    assert!(w.saw("one"));

    w.advance(REFRESH_MS - 1.);
    assert_eq!(w.issued.len(), 1);
    w.advance(1.);
    assert_eq!(w.live(), [id]);
    let c = &w.connections[&id];
    assert_eq!(c.tokens(), [&w.issued[0], &w.issued[1]]);
    let subscriptions = c.count("ModifyQuerySet");
    w.saw("");
    w.rows.push("two");
    w.transition(id, None, None);
    assert!(w.saw("two"));
    assert_eq!(w.connections[&id].count("ModifyQuerySet"), subscriptions);

    // The next connection carries the newest token, and the reason goes away.
    w.close(id, 1012, "Service restart");
    assert!(w.saw(r#"Record([Bool(false), Number(1012.0), Str("Service restart")])"#));
    w.advance(2000.);
    let [next] = w.live().try_into().unwrap();
    assert_eq!(w.connections[&next].tokens(), [&w.issued[1]]);
    let seen = w.seen.join("\n");
    assert!(seen.contains(OPEN) && seen.contains("two"), "{seen}");
    w.close(next, 1006, "");
    assert!(w.saw(r#"Record([Bool(false), Number(1006.0), Str("")])"#));
    w.advance(5000.);

    w.start("signOut", &[]);
    assert!(w.session_ended);
    assert!(w.saw("Ok(Bool(false))"));
    assert!(w.live().is_empty());
    let connections = w.connections.len();
    w.advance(REFRESH_MS * 2.);
    assert_eq!(w.connections.len(), connections);
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_account_says_why_nobody_is_signed_in() {
    let mut w = World::new();
    w.start("account", &[]);
    w.start("signIn", &["kit", "wrong"]);
    assert!(w.saw("INVALID_CREDENTIALS"));
    assert!(w.live().is_empty());

    w.refuses = true;
    w.start("signIn", &["kit", "a long password"]);
    assert!(w.saw("TOKEN_REFUSED"));
    assert!(w.live().is_empty());
    // The first token and three new ones.
    assert_eq!(w.issued.len(), 4);

    w.refuses = false;
    w.sign_in();
    assert!(w.saw(SIGNED_IN));
    w.session_ended = true;
    w.advance(REFRESH_MS);
    assert!(w.saw("SESSION_ENDED"));
    assert!(w.live().is_empty());
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_in_fails_without_a_server() {
    for network in [Network::Down, Network::Silent] {
        let mut w = World::new();
        w.network = network;
        w.start("signIn", &["kit", "a long password"]);
        w.advance(SIGN_IN_MS - 1.);
        assert!(!w.saw("Err("));
        w.advance(1.);
        assert!(w.saw("Err("));
        let connections = w.connections.len();
        w.advance(REFRESH_MS);
        assert_eq!(w.connections.len(), connections);

        w.network = Network::Up;
        w.start("account", &[]);
        w.start("signIn", &["kit", "a long password"]);
        assert!(w.saw(SIGNED_IN));
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_out_ends_what_waits() {
    // A sign-in that waits for the answer to its password, and then to its token.
    for asks in [true, false] {
        let mut w = World::new();
        w.start("account", &[]);
        if asks {
            w.network = Network::Silent;
        }
        w.ignores_tokens = true;
        w.start("signIn", &["kit", "a long password"]);
        assert!(!w.saw("Ok("));
        w.start("signOut", &[]);
        w.advance(3000.);
        assert_eq!(
            w.seen.join(" ").matches("Ok(Bool(false))").count(),
            2,
            "{asks}"
        );
        w.advance(REFRESH_MS);
        assert!(!w.saw(SIGNED_IN));
    }

    // A refresh that waits for the network: it signs nobody out, and it ends with the sign-out.
    let mut w = World::new();
    w.start("account", &[]);
    let id = w.sign_in();
    w.network = Network::Down;
    w.close(id, 1006, "");
    w.advance(REFRESH_MS * 2.);
    assert!(!w.saw("SESSION_ENDED"));
    w.start("signOut", &[]);
    w.advance(3000.);
    let connections = w.connections.len();
    w.advance(REFRESH_MS * 2.);
    assert_eq!(w.connections.len(), connections);
    assert_eq!(w.actor.next_timer_ms(), None);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_in_wins_over_a_sign_out_that_still_waits() {
    // The wait ends after the sign-in, or while the sign-in waits for the answer to its token.
    for asks in [false, true] {
        let mut w = World::new();
        w.start("account", &[]);
        let first = w.sign_in();
        w.network = Network::Down;
        w.close(first, 1006, "");
        w.start("signOut", &[]);
        assert!(!w.saw("Ok(Bool(false))"));

        w.network = Network::Up;
        w.ignores_tokens = asks;
        let id = w.sign_in();
        assert_eq!(w.saw("Ok(Bool(true))"), !asks);
        w.advance(3000.);
        // The sign-out ends in time, also while nobody answers the new token.
        assert_eq!(w.seen, ["Ok(Bool(true))"]);
        assert_eq!(w.live(), [id]);
        assert_eq!(w.kept().as_deref(), Some("REFRESH1"));
        if asks {
            w.seen.clear();
            w.ignores_tokens = false;
            w.answer(
                id,
                json!({"type":"Authenticate","baseVersion":0,"value":w.issued[1]}),
            );
            assert!(w.saw("Ok(Bool(true))"));
        }
        w.start("messages", &["general"]);
        assert!(w.saw("one"));
        assert_eq!(w.actor.take_diagnostics(), []);
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_out_waits_for_the_answer_to_a_new_sign_in() {
    for answers in [true, false] {
        let mut w = World::new();
        let first = w.sign_in();
        assert!(w.saw("Ok(Bool(true))"));
        w.network = Network::Down;
        w.close(first, 1006, "");
        w.start("signOut", &[]);
        w.network = Network::Silent;
        w.start("signIn", &["kit", "a long password"]);
        w.advance(SIGN_IN_MS - 1.);
        assert!(w.seen.is_empty(), "{answers}: {:?}", w.seen);
        if answers {
            let [id] = w.live().try_into().unwrap();
            w.actor.hear_socket(id, SocketEvent::Open(String::new()));
            w.network = Network::Up;
            w.settle();
            assert_eq!(w.seen, ["Ok(Bool(true))"; 2]);
        } else {
            w.advance(1.);
            assert!(w.saw("Ok(Bool(false))"));
            assert_eq!(w.kept(), None);
        }
        assert_eq!(w.actor.take_diagnostics(), []);
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_account_ignores_the_connection_before() {
    let mut w = World::new();
    w.start("account", &[]);
    w.start("connection", &[]);
    let old = w.sign_in();
    w.holds_closes = true;
    w.start("signOut", &[]);
    assert_eq!(w.actor.next_timer_ms(), None);
    w.holds_closes = false;
    w.start("signIn", &["kit", "a long password"]);
    assert!(w.saw(SIGNED_IN));
    w.close(old, 1006, "");
    assert!(!w.saw("1006"));
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_in_outlives_the_app_until_the_sign_out() {
    let mut w = World::new();
    w.sign_in();
    assert_eq!(w.kept().as_deref(), Some("REFRESH0"));
    // Nothing but a timer runs when the token is replaced.
    w.advance(REFRESH_MS);
    assert_eq!(w.kept().as_deref(), Some("REFRESH1"));

    // The next launch has no network at first.
    w.network = Network::Down;
    w.restart();
    w.advance(SIGN_IN_MS * 2.);
    assert!(!w.saw(SIGNED_IN));
    assert_eq!(w.kept().as_deref(), Some("REFRESH1"));
    w.network = Network::Up;
    w.advance(REFRESH_MS / 2.);
    assert!(w.saw(SIGNED_IN));
    assert_eq!(w.kept().as_deref(), Some("REFRESH2"));
    let [id] = w.live().try_into().unwrap();
    assert_eq!(w.connections[&id].tokens(), [&w.issued[2]]);
    w.start("messages", &["general"]);
    assert!(w.saw("one"));

    w.start("signOut", &[]);
    assert_eq!(w.kept(), None);
    w.restart();
    assert!(!w.saw(SIGNED_IN));
    assert!(w.connections.is_empty());
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_session_that_ended_is_forgotten_at_launch() {
    let mut w = World::new();
    w.sign_in();
    w.session_ended = true;
    w.restart();
    assert!(w.saw("SESSION_ENDED"));
    assert_eq!(w.kept(), None);
    assert!(w.live().is_empty());
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_app_that_cannot_reach_the_token_asks_for_the_password() {
    let mut w = World::new();
    w.sign_in();
    *w.store.unavailable.lock().unwrap() = true;
    w.restart();
    assert!(!w.saw("Err("));
    assert!(w.connections.is_empty());
    assert_eq!(w.kept().as_deref(), Some("REFRESH0"));

    w.sign_in();
    assert!(w.saw(SIGNED_IN));
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_HTTP"]
fn a_convex_sign_in_over_http_outlives_a_lost_network() {
    let mut w = World::of(App::Http);
    w.start("account", &[]);
    w.start("signIn", &["kit", "wrong"]);
    assert!(w.saw("INVALID_CREDENTIALS"));
    let id = w.sign_in();
    assert!(w.saw(SIGNED_IN));
    assert_eq!(
        w.connections.len(),
        1,
        "a server of its own needs no second connection"
    );
    assert_eq!(w.kept().as_deref(), Some("REFRESH"));

    *w.http.offline.lock().unwrap() = true;
    w.advance(REFRESH_MS + 1000.);
    assert_eq!(w.connections[&id].tokens(), [&w.issued[0]]);
    *w.http.offline.lock().unwrap() = false;
    w.advance(2000.);
    assert_eq!(w.connections[&id].tokens(), [&w.issued[0], &w.issued[1]]);
    assert_eq!(w.live(), [id]);
    assert!(!w.saw("SESSION_ENDED"));

    *w.http.ended.lock().unwrap() = true;
    w.advance(REFRESH_MS);
    assert!(w.saw("SESSION_ENDED"));
    assert_eq!(w.kept(), None);
    assert!(w.live().is_empty());
    assert_eq!(w.actor.next_timer_ms(), None);

    // A sign-out also ends the pause before the next try.
    *w.http.ended.lock().unwrap() = false;
    w.sign_in();
    *w.http.offline.lock().unwrap() = true;
    w.advance(REFRESH_MS);
    assert!(w.actor.next_timer_ms().is_some());
    w.start("signOut", &[]);
    assert_eq!(w.actor.next_timer_ms(), None);
    assert_eq!(w.actor.take_diagnostics(), []);
}

/// A server can end a session whose token is used twice.
#[test]
#[ignore = "needs the guide's app at CONVEX_HTTP"]
fn a_convex_token_is_exchanged_once_at_a_time() {
    let mut w = World::of(App::Http);
    w.start("account", &[]);
    let id = w.sign_in();
    w.holds_requests = true;
    w.advance(REFRESH_MS);
    // The connection drops meanwhile, and the next one refuses the token.
    w.refuses = true;
    w.close(id, 1006, "");
    w.advance(2000.);
    assert!(w.connections.len() > 1);
    w.refuses = false;
    w.holds_requests = false;
    w.settle();
    assert_eq!(w.http.exchanges(), 2);
    let [next] = w.live().try_into().unwrap();
    assert!(w.connections[&next].signed_in);
    assert!(!w.saw("TOKEN_REFUSED"));

    // Two screens resume the sign-in at launch.
    w.holds_requests = true;
    w.restart();
    w.start("resume", &[]);
    w.holds_requests = false;
    w.settle();
    assert_eq!(w.http.exchanges(), 3);
    assert_eq!(w.live().len(), 1);
    assert_eq!(w.seen.join(" ").matches("Ok(Bool(true))").count(), 2);
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_resume_waits_for_the_sign_in_that_runs() {
    for refuses in [true, false] {
        let mut w = World::new();
        w.start("account", &[]);
        w.ignores_tokens = true;
        w.start("signIn", &["kit", "a long password"]);
        w.start("resume", &[]);
        assert!(!w.saw("Ok("), "the server has not answered to the token");

        w.ignores_tokens = false;
        w.refuses = refuses;
        let [id] = w.live().try_into().unwrap();
        w.close(id, 1006, "");
        w.advance(5000.);
        let answer = format!("Ok(Bool({}))", !refuses);
        assert_eq!(w.seen.join(" ").matches(&answer).count(), 2, "{refuses}");
        assert_eq!(w.actor.take_diagnostics(), []);
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_HTTP"]
fn a_convex_resume_ends_with_a_sign_out_or_another_sign_in() {
    // The answer to the exchange arrives after the other call, or just before it.
    for before in [false, true] {
        for next in ["signOut", "signIn"] {
            let mut w = World::of(App::Http);
            w.sign_in();
            w.holds_requests = true;
            w.restart();
            w.seen.clear();
            let request = w.actor.take_fetch().unwrap();
            *w.http.token.lock().unwrap() = token(9);
            let reply = request.send(w.http.clone());
            let args: &[&str] = match next {
                "signIn" => &["kit", "a long password"],
                _ => &[],
            };
            let args = Value::list(args.iter().map(|&arg| Value::str(arg)).collect()).to_bytes();
            let instance = w.actor.instance();
            if before {
                w.actor.complete_fetch(reply);
                (w.actor.start_local_call(&instance, &w.app, next, &args)).unwrap();
            } else {
                (w.actor.start_local_call(&instance, &w.app, next, &args)).unwrap();
                w.settle();
                w.actor.complete_fetch(reply);
            }
            w.holds_requests = false;
            w.settle();
            let signed_in = next == "signIn";
            assert_eq!(w.live().len(), usize::from(signed_in), "{before} {next}");
            assert_eq!(w.kept().is_some(), signed_in, "{before} {next}");
            let revoked = w.http.heard.lock().unwrap().contains(&"sign-out".into());
            assert_eq!(revoked, !signed_in, "{before} {next}");
            assert!(w.saw("Ok(Bool(false))"), "{before} {next}");
            for c in w.connections.values().filter(|c| !c.closed) {
                assert_eq!(c.tokens(), [w.issued.last().unwrap()], "{before} {next}");
            }
            assert_eq!(w.actor.take_diagnostics(), []);
        }
    }
}

#[test]
#[ignore = "needs the guide's app at CONVEX_HTTP"]
fn a_convex_resume_takes_an_empty_text_for_no_token() {
    let mut w = World::of(App::Http);
    let kept = ("convex.refresh".into(), String::new());
    w.store.items.lock().unwrap().extend([kept]);
    w.restart();
    assert!(w.saw("Ok(Bool(false))"));
    assert_eq!(w.http.exchanges(), 0);
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_out_during_a_resume_ends_the_session() {
    for answers in [true, false] {
        let mut w = World::new();
        w.sign_in();
        w.network = Network::Down;
        w.restart();
        w.start("signOut", &[]);
        assert_eq!(w.kept(), None, "{answers}");
        if answers {
            w.network = Network::Up;
        }
        w.advance(3000.);
        assert_eq!(w.session_ended, answers);
        assert!(w.live().is_empty(), "{answers}");
        assert_eq!(w.actor.next_timer_ms(), None, "{answers}");
        assert!(!w.saw(SIGNED_IN));
        assert_eq!(w.actor.take_diagnostics(), []);
    }
}

/// The device kept the token readable until the restore had read it.
#[test]
#[ignore = "needs the guide's app at CONVEX_ACCOUNT"]
fn a_convex_sign_out_during_a_resume_needs_no_second_read() {
    let mut w = World::new();
    w.sign_in();
    w.network = Network::Down;
    w.restart();
    *w.store.unavailable.lock().unwrap() = true;
    w.network = Network::Up;
    w.start("signOut", &[]);
    w.advance(3000.);
    assert!(w.session_ended);
    assert!(
        w.saw("EUNAVAILABLE_LOCKED"),
        "the device still has the token"
    );
    assert!(w.live().is_empty());
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_HTTP"]
fn a_convex_write_belongs_to_one_sign_in() {
    let mut w = World::of(App::Http);
    let id = w.sign_in();
    w.start("messages", &["general"]);
    w.network = Network::Down;
    w.close(id, 1006, "");
    w.start("send", &["general"]);
    assert!(!w.saw("Signed out"));
    w.start("signOut", &[]);
    assert!(w.saw("Signed out"));

    // The app still reads the list of the sign-in before.
    w.network = Network::Up;
    *w.http.ended.lock().unwrap() = false;
    let next = w.sign_in();
    w.start("send", &["general"]);
    assert!(w.saw(r#"Ok(Str("ok"))"#));
    assert_eq!(w.rows, ["one", "sent"]);
    let asked = |m: &&Json| m.to_string().contains("messages:list");
    assert_eq!(w.connections[&next].heard.iter().find(asked), None);
    assert_eq!(w.actor.take_diagnostics(), []);
}
