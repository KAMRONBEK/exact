//! The reads, writes, pictures and motion of an app beside its account (LLP 1231.000 D24).
use super::*;
use exact_auth_test_idp::{Call, FaultConfig};
use exact_plan::Value;
use std::net::TcpListener;
use std::time::Instant;

const WAIT: Duration = Duration::from_secs(8);
const READS: usize = 6;

/// Notes with six reads of a page, three writes, six pictures, and a read that no sign-in guards.
fn source() -> String {
    fixture::NOTES
        .replacen(
            "collection notes",
            r#"type Item = { name: string }

source item(id: string) -> Item:
  url "http://127.0.0.1:8787/api/app/items/{id}"
  header "Authorization" "Bearer {secret:auth.access_token}"

source always() -> Item:
  url "http://127.0.0.1:8787/api/app/always"

source add(name: string) -> Item:
  method "POST"
  url "http://127.0.0.1:8787/api/app/items"
  header "Authorization" "Bearer {secret:auth.access_token}"
  body json

source rename(name: string) -> Item:
  method "PATCH"
  url "http://127.0.0.1:8787/api/app/items"
  header "Authorization" "Bearer {secret:auth.access_token}"
  body json

source photo(id: string) -> Image:
  url "http://127.0.0.1:8787/api/app/photos/{id}"
  header "Authorization" "Bearer {secret:auth.access_token}"

collection notes"#,
            1,
        )
        .replacen(
            "  resource wall",
            r#"  state page = "a"
  derive ids = ["1", "2", "3", "4", "5", "6"].map(n => page + n)
  derive shown = signedIn && page != "p" ? ids : []
  derive pictured = signedIn && page == "p" ? ids : []
  resource items = item(id) for id in shown
  resource photos = photo(id) for id in pictured
  resource anyone = always()
  derive alwaysSaid = anyone.name
  mutation first as shape Item
  mutation second as shape Item
  mutation third as shape Item
  derive firstSaid = match first { case some(r) => r.name, case none => "" }
  derive secondSaid = match second { case some(r) => r.name, case none => "" }
  derive thirdSaid = match third { case some(r) => r.name, case none => "" }
  derive firstWhy = match failure(first) { case some(f) => "failed", case none => "" }
  derive secondWhy = match failure(second) { case some(f) => "failed", case none => "" }
  derive said = ids.map((id, i) => items.at(i)?.name ?? "").join("|")
  action turn:
    page = page == "a" ? "b" : "c"
  action picture:
    page = "p"
  action sendFirst:
    send first = add("one")
  action sendSecond:
    send second = add("two")
  action sendThird:
    send third = rename("three")
  resource wall"#,
            1,
        )
        .replacen(
            "    column gap=8:\n",
            r#"    column gap=8:
      text `${said}${alwaysSaid}${firstSaid}${firstWhy}${secondSaid}${secondWhy}${thirdSaid}`
      for id, i in pictured key=id:
        image (photos.at(i)?.src ?? "") alt=id width=16 height=16
"#,
            1,
        )
}

struct App {
    fixture: fixture::Notebook,
    /// What the provider passes on of the app's own requests.
    calls: Receiver<Call>,
    store: SharedStore<OAuthMemoryStore>,
}

fn app() -> App {
    app_of(&source())
}

fn app_of(source: &str) -> App {
    let (service, calls) = mpsc::channel();
    let manifest = include_str!("../../../../../apps/notes/release/app.json");
    App {
        fixture: fixture::notebook_serving(service, source, manifest, &[]).unwrap(),
        calls,
        store: SharedStore::new(OAuthMemoryStore::new()),
    }
}

impl App {
    /// A window whose sign-ins choose `accounts` in turn.
    fn open(&self, accounts: &[&'static str]) -> Window<'_> {
        let accounts = Mutex::new(accounts.to_vec());
        let authorize: Authorize = Arc::new(move |step, _| {
            let account = accounts.lock().unwrap().remove(0);
            granted(step, account)
        });
        let (mut channels, _) = origin::tests::channels(
            Default::default(),
            #[cfg(feature = "commands")]
            true,
        );
        let answers = Answers {
            pictures: Some(Box::new(reads::Reads::open)),
            ..Default::default()
        };
        let session = start(
            config(&self.fixture),
            &self.store,
            authorize,
            crate::desktop::screen::tests::facts::font(),
            &mut channels,
            (540, 480),
            false,
            answers,
        );
        Window {
            app: self,
            session: session.unwrap(),
            events: channels.events,
        }
    }

    /// The next of the app's requests that has come.
    fn next(&self, wait: Duration) -> Option<Call> {
        let call = self.calls.recv_timeout(wait).ok()?;
        let open = call.path == "/api/app/always";
        assert_eq!(call.account.is_none(), open, "{}", call.path);
        Some(call)
    }

    /// How many requests of `method` the provider refused for their token.
    fn refused(&self, method: &str) -> usize {
        let served = self.fixture.provider.served();
        let of = |r: &&exact_auth_test_idp::Served| r.method == method && r.status == 401;
        served.iter().filter(of).count()
    }
}

/// The session of a window, which the test runs itself. What it sends it has sent when `settle`
/// returns, and `Lanes::out` counts it.
struct Window<'a> {
    app: &'a App,
    session: Session<'a, OAuthMemoryStore>,
    events: Receiver<Action>,
}

impl Window<'_> {
    fn act(&mut self, action: &str) {
        let engine = self.session.door.engine().unwrap();
        engine.engine_mut().act_by_name(action, &[]).unwrap();
        self.session.settle().unwrap();
    }

    /// Run the session until `ready` finds what it waits for.
    #[track_caller]
    fn until<T>(&mut self, mut ready: impl FnMut(&mut Self) -> Option<T>) -> T {
        let end = Instant::now() + WAIT;
        loop {
            self.session.settle().unwrap();
            if let Some(found) = ready(self) {
                return found;
            }
            assert!(Instant::now() < end, "nothing came");
            let _ = self.events.recv_timeout(Duration::from_millis(20));
        }
    }

    /// The shown box of this name.
    fn node(&self, name: &str) -> Option<u32> {
        let view = self.session.surface().view;
        let mut nodes = view.companion.nodes.keys().copied();
        nodes.find(|node| view.snapshot.name(*node).as_deref() == Some(name))
    }

    fn derived(&self, name: &str) -> Option<Value> {
        let engine = self.session.door.engine_ref()?.engine();
        engine.derive_by_name(name).cloned()
    }

    #[track_caller]
    fn says(&mut self, name: &str, text: &str) {
        let is = |w: &mut Self| (w.derived(name)?.as_str()? == text).then_some(());
        self.until(is);
    }

    #[track_caller]
    fn call(&mut self) -> Call {
        self.until(|w| w.app.next(Duration::ZERO))
    }

    /// The reads and writes on the wire now. The session has sent what it can send.
    #[track_caller]
    fn sends(&mut self, out: (usize, usize)) {
        self.session.settle().unwrap();
        assert_eq!(self.session.lanes.out(), out);
    }

    /// Wait until each request has its answer, also the profile's, which the provider gives.
    #[track_caller]
    fn rests(&mut self) {
        self.until(|w| (w.session.lanes.out() == (0, 0)).then_some(()));
    }

    /// The read that no sign-in guards, which every page makes.
    #[track_caller]
    fn always(&mut self) {
        let call = self.call();
        assert_eq!(call.path, "/api/app/always");
        call.answer("200 OK", "", r#"{"name":"always"}"#);
    }

    /// [`Self::sign_in`] from the page that a new window shows.
    #[track_caller]
    fn sign_in_first(&mut self, account: &str) {
        self.always();
        self.sign_in(account);
    }

    #[track_caller]
    fn sign_in(&mut self, account: &str) {
        self.until(|w| matches!(w.derived("signedIn"), Some(Value::Bool(false))).then_some(()));
        self.act("signIn");
        self.page("a", account, READS + 1);
    }

    /// Answer the `count` reads of `page` with their own names.
    #[track_caller]
    fn page(&mut self, page: &str, account: &str, count: usize) {
        let mut asked: Vec<_> = (0..count)
            .map(|_| {
                let call = self.call();
                let id = call.path.rsplit('/').next().unwrap().to_owned();
                let token = (id != "always").then_some(account);
                let asks = (call.method.as_str(), call.account.as_deref());
                assert_eq!(asks, ("GET", token));
                call.answer("200 OK", "", &format!(r#"{{"name":"{id}"}}"#));
                id
            })
            .collect();
        asked.sort();
        let ids: Vec<_> = (1..=READS).map(|n| format!("{page}{n}")).collect();
        assert_eq!(asked[..READS], ids);
        assert!(asked[READS..].iter().all(|id| id == "always"));
        self.says("said", &ids.join("|"));
        self.rests();
    }

    fn finish(self) -> (Result<(), String>, Receiver<Action>) {
        #[cfg(feature = "commands")]
        let ticket = crate::desktop::windows::Ticket::for_port(None);
        let Self {
            session, events, ..
        } = self;
        let closed = session.finish(
            &events,
            #[cfg(feature = "commands")]
            &ticket,
        );
        (closed, events)
    }

    /// Close the window. Each request holds a sender of `events` until it has its answer, so
    /// one that the test does not expect shows here at the latest.
    #[track_caller]
    fn end(self) {
        let app = self.app;
        let (closed, events) = self.finish();
        closed.unwrap();
        let end = Instant::now() + WAIT;
        while !matches!(events.recv_timeout(Duration::from_millis(20)), Err(ENDED)) {
            if let Some(call) = app.next(Duration::ZERO) {
                panic!("{} {} was sent", call.method, call.path);
            }
            assert!(Instant::now() < end, "a request goes on");
        }
        assert!(app.next(Duration::ZERO).is_none());
    }
}

const ENDED: mpsc::RecvTimeoutError = mpsc::RecvTimeoutError::Disconnected;

fn posted(call: &Call, account: &str, name: &str) {
    let method = if name == "three" { "PATCH" } else { "POST" };
    assert_eq!(
        (call.method.as_str(), call.path.as_str()),
        (method, "/api/app/items")
    );
    assert_eq!(call.account.as_deref(), Some(account));
    let body: serde_json::Value = serde_json::from_slice(&call.body).unwrap();
    assert_eq!(body, serde_json::json!({ "name": name }));
}

/// The app's reads and writes carry the token of the account. Writes go one at a time, and one
/// refresh serves every request that the provider answered with 401.
#[test]
fn an_account_reads_and_writes_and_refreshes_once() {
    let app = app();
    let mut window = app.open(&["north"]);
    window.sign_in_first("north");

    for action in ["sendFirst", "sendSecond", "sendThird"] {
        window.act(action);
    }
    for (said, name) in [
        ("firstSaid", "one"),
        ("secondSaid", "two"),
        ("thirdSaid", "three"),
    ] {
        window.sends((0, 1));
        let call = window.call();
        posted(&call, "north", name);
        call.answer("200 OK", "", &format!(r#"{{"name":"saved {name}"}}"#));
        window.says(said, &format!("saved {name}"));
    }
    window.sends((0, 0));

    window.act("turn");
    window.sends((4, 0));
    window.page("b", "north", READS);
    app.fixture.provider.expire_access();
    window.act("turn");
    window.page("c", "north", READS);
    assert_eq!(app.fixture.provider.refreshes(), 1);
    window.end();
}

/// A write keeps its turn through a 401, the renewal and the retry. The next leaves after it.
#[test]
fn a_write_keeps_its_turn_while_its_token_is_renewed() {
    let app = app();
    let provider = &app.fixture.provider;
    let mut window = app.open(&["north"]);
    window.sign_in_first("north");
    provider.expire_access();
    provider.hold_refresh();
    window.act("sendFirst");
    window.act("sendSecond");
    window.until(|_| provider.wait_refresh_held(Duration::ZERO).then_some(()));
    window.sends((0, 0));
    provider.release_refresh();
    let first = window.call();
    posted(&first, "north", "one");
    window.sends((0, 1));
    first.answer("200 OK", "", r#"{"name":"one"}"#);
    let second = window.call();
    posted(&second, "north", "two");
    second.answer("200 OK", "", r#"{"name":"two"}"#);
    window.says("secondSaid", "two");
    assert_eq!((app.refused("POST"), provider.refreshes()), (1, 1));

    // A renewal that fails gives the turn to the next write.
    provider.set_faults(FaultConfig {
        http_500_token: true,
        ..Default::default()
    });
    provider.expire_access();
    window.act("sendFirst");
    window.act("sendSecond");
    window.says("firstWhy", "failed");
    window.says("secondWhy", "failed");
    assert_eq!(app.refused("POST"), 3);
    window.end();
}

/// The page that a change of login opens can ask at once, before the window has run again.
#[test]
fn a_new_login_sends_what_its_page_asks_for_at_once() {
    let app = app();
    let mut window = app.open(&["north"]);
    window.always();
    window.says("alwaysSaid", "always");
    // Another program locks the keyring and opens it again.
    app.store.backend().set_locked(true);
    window.sends((0, 0));
    let locked = window.session.door.generation();
    app.store.backend().set_locked(false);
    window.sends((1, 0));
    assert_ne!(window.session.door.generation(), locked);
    window.always();
    window.says("alwaysSaid", "always");
    window.end();
}

/// A write that waits when the person signs out is never sent, and the answer to the one on the
/// wire reaches nobody. Neither holds up the next account.
#[test]
fn signing_out_in_the_middle_of_a_write_sends_nothing_more() {
    let app = app();
    let mut window = app.open(&["north", "south"]);
    window.sign_in_first("north");
    window.act("sendFirst");
    window.act("sendSecond");
    let held = window.call();
    posted(&held, "north", "one");

    window.act("signOut");
    window.always();
    window.sign_in("south");
    window.act("sendSecond");
    let next = window.call();
    posted(&next, "south", "two");
    held.answer("200 OK", "", r#"{"name":"of north"}"#);
    next.answer("200 OK", "", r#"{"name":"of south"}"#);
    window.says("secondSaid", "of south");
    window.says("firstSaid", "");
    window.sends((0, 0));
    window.end();
}

/// The window closes once the write on the wire has its answer, also when the collection could
/// not save an edit, which it then reports.
#[test]
fn closing_lets_a_write_end() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    for saves in [true, false] {
        let app = app();
        let mut window = app.open(&["north"]);
        window.sign_in_first("north");
        window.act("sendFirst");
        let call = window.call();
        if !saves {
            let engine = window.session.door.engine().unwrap();
            let text = Value::from("Unsaved");
            engine
                .engine_mut()
                .act_by_name("typeDraft", &[text])
                .unwrap();
            window.sends((0, 1));
            let node = window.until(|w| w.node("Add note"));
            let engine = window.session.door.engine().unwrap();
            engine.post(exact_engine_api::Event::Press { node });
            while engine.run() != exact_engine_api::Verdict::Idle {}
            assert_eq!(engine.unsaved(), 1);
            app.store.backend().set_locked(true);
        }
        let (finishes, finishing) = mpsc::channel();
        window.session.lanes.finishes = Some(finishes);
        let answered = &AtomicBool::new(false);
        let closed = std::thread::scope(|all| {
            all.spawn(move || {
                // The window drops its sender if it closes without waiting.
                finishing.recv().expect("the window left its write");
                answered.store(true, SeqCst);
                call.answer("200 OK", "", r#"{"name":"late"}"#);
            });
            let (closed, _events) = window.finish();
            assert!(answered.load(SeqCst), "the window did not wait");
            closed
        });
        match saves {
            true => closed.unwrap(),
            false => assert!(closed.unwrap_err().contains("Some edits may be missing")),
        }
    }
}

/// Four pictures are on the wire when the person signs out. The two in the queue hold a token
/// that was filled before, and must not take it out.
#[test]
fn signing_out_drops_the_pictures_that_wait() {
    let app = app();
    let mut window = app.open(&["north", "south"]);
    window.sign_in_first("north");
    window.act("picture");
    let held: Vec<_> = (0..4).map(|_| window.call()).collect();
    assert!(held
        .iter()
        .all(|call| call.path.starts_with("/api/app/photos/p")));
    window.act("signOut");
    window.always();
    for call in held {
        call.answer("404 Not Found", "", "");
    }
    window.sign_in("south");
    window.act("picture");
    for _ in 0..READS {
        let call = window.call();
        assert_eq!(call.account.as_deref(), Some("south"));
        call.answer("404 Not Found", "", "");
    }
    window.end();
}

/// A redirect is an answer like any other status. Nothing follows it, with or without the token.
#[test]
fn a_redirect_takes_no_token_to_another_origin() {
    let elsewhere = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let address = elsewhere.local_addr().unwrap();
    for (status, asks) in [
        ("302 Found", "turn"),
        ("307 Temporary Redirect", "turn"),
        ("302 Found", "picture"),
        ("307 Temporary Redirect", "picture"),
    ] {
        let app = app();
        let location = format!("Location: http://{address}/taken\r\n");
        let mut window = app.open(&["north"]);
        window.sign_in_first("north");
        window.act("sendFirst");
        window.call().answer(status, &location, "");
        window.says("firstWhy", "failed");
        window.act(asks);
        for _ in 0..READS {
            window.call().answer(status, &location, "");
        }
        window.end();
        let visit = elsewhere.accept().map(|_| ()).map_err(|e| e.kind());
        assert_eq!(visit, Err(std::io::ErrorKind::WouldBlock), "{status}");
    }
}

/// The window compares the issuer with the address that leaves, not with the one in the plan.
#[test]
fn a_token_leaves_only_for_the_issuer() {
    let app = app();
    let mut window = app.open(&["north"]);
    window.sign_in_first("north");
    "http://127.0.0.1:1".clone_into(&mut window.session.issuer);
    for action in ["sendFirst", "turn", "picture"] {
        window.act(action);
        window.sends((0, 0));
    }
    window.says("firstWhy", "failed");
    window.end();
}

/// Another program takes the store before the window refuses a write, so the app hears of it
/// later. The next write waits for that.
#[test]
fn a_refused_write_keeps_its_turn_until_the_app_hears_of_it() {
    let tell = r#"source tell(name: string) -> Item:
  method "POST"
  url "http://127.0.0.1:8787/api/app/always"
  body json

collection notes"#;
    let source = source().replacen("collection notes", tell, 1).replacen(
        "send second = add(",
        "send second = tell(",
        1,
    );
    let app = app_of(&source);
    let mut window = app.open(&["north"]);
    window.sign_in_first("north");
    let session = &mut window.session;
    "http://127.0.0.1:1".clone_into(&mut session.issuer);
    let engine = session.door.engine().unwrap().engine_mut();
    for action in ["sendFirst", "sendSecond"] {
        engine.act_by_name(action, &[]).unwrap();
    }
    let writes = session.door.take_outbound().requests;
    assert_eq!(writes.len(), 2);
    writes.into_iter().for_each(|work| session.lanes.push(work));
    let busy = app.store.lease().unwrap();
    session.send_waiting();
    assert_eq!(session.lanes.waiting(), 1);
    drop(busy);
    let call = window.call();
    assert_eq!(call.method, "POST");
    window.says("firstWhy", "failed");
    call.answer("200 OK", "", r#"{"name":"two"}"#);
    window.says("secondSaid", "two");
    window.end();
}

/// The head and body of the next request at `server`, answered with `reply`.
#[track_caller]
fn served(window: &mut Window, server: &TcpListener, reply: &str) -> String {
    use std::io::{Read, Write};
    let (mut stream, _) = window.until(|_| server.accept().ok());
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let whole = |text: &str| {
        let (head, body) = text.split_once("\r\n\r\n")?;
        let size = head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let length = name.eq_ignore_ascii_case("content-length");
            length.then(|| value.parse::<usize>().unwrap())
        });
        (body.len() >= size.unwrap_or(0)).then_some(())
    };
    let mut text = String::new();
    while whole(&text).is_none() {
        let mut bytes = [0; 1024];
        let read = stream.read(&mut bytes).unwrap();
        assert!(read > 0, "{text}");
        text.push_str(std::str::from_utf8(&bytes[..read]).unwrap());
    }
    let length = reply.len();
    let head = "HTTP/1.1 200 OK\r\nConnection: close";
    write!(stream, "{head}\r\nContent-Length: {length}\r\n\r\n{reply}").unwrap();
    text
}

/// A request without the token goes to another address, with the headers that it declares.
#[test]
fn an_account_app_asks_another_address_without_its_token() {
    let elsewhere = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let address = elsewhere.local_addr().unwrap();
    let open = format!(
        r#"source open() -> Item:
  url "http://{address}/open"
  header "Content-Type" "text/plain"

source tell(name: string) -> Item:
  method "POST"
  url "http://{address}/tell"
  header "apikey" "public"
  body json

collection notes"#
    );
    let source = source()
        .replacen("collection notes", &open, 1)
        .replacen("resource anyone = always()", "resource anyone = open()", 1)
        .replacen("send first = add(\"one\")", "send first = tell(\"one\")", 1);
    let app = app_of(&source);
    let mut window = app.open(&["north"]);
    let bare = |request: &str, first: &str| {
        assert!(request.starts_with(first), "{request}");
        assert!(
            !request.to_lowercase().contains("authorization"),
            "{request}"
        );
    };
    let read = served(&mut window, &elsewhere, r#"{"name":"open"}"#);
    bare(&read, "GET /open ");
    assert!(read.to_lowercase().contains("content-type: text/plain"));
    window.says("alwaysSaid", "open");
    window.act("signIn");
    bare(
        &served(&mut window, &elsewhere, r#"{"name":"open"}"#),
        "GET /open ",
    );
    window.page("a", "north", READS);
    window.act("sendFirst");
    let told = served(&mut window, &elsewhere, r#"{"name":"told"}"#);
    bare(&told, "POST /tell ");
    assert!(
        told.contains("apikey: public") && told.ends_with(r#"{"name":"one"}"#),
        "{told}"
    );
    window.says("firstSaid", "told");
    window.end();
}

/// No field of an answer has a meaning for the window: `subject` can be the one of a mail. An
/// app that shows a profile compares it with its account, as Notes does.
#[test]
fn an_answer_can_have_any_subject() {
    for (ty, pointer, reply, subject) in [
        ("string", "", r#"{"subject":"Picnic"}"#, "Picnic"),
        (
            "string",
            "/data",
            r#"{"subject":"no","data":{"subject":"Picnic"}}"#,
            "Picnic",
        ),
        ("number", "", r#"{"subject":7}"#, "7"),
        ("string?", "", r#"{"subject":null}"#, "none"),
    ] {
        let mail = format!(
            r#"type Mail = {{ subject: {ty} }}

source latest() -> Mail:
  url "http://127.0.0.1:8787/api/app/latest"
  header "Authorization" "Bearer {{secret:auth.access_token}}"
{}
collection notes"#,
            match pointer {
                "" => String::new(),
                at => format!("  pointer \"{at}\"\n"),
            }
        );
        let text = match ty {
            "string?" => "mail.subject ?? \"none\"",
            _ => "`${mail.subject}`",
        };
        let source = fixture::NOTES
            .replacen("http://127.0.0.1:8787/api/me", "http://127.0.0.1:8787/api/app/me", 1)
            .replacen("collection notes", &mail, 1)
            .replacen(
                "  resource wall",
                &format!(
                    "  resource mail = latest() when account.state == \"signed-in\"\n  derive mailSaid = current(mail) ? {text} : \"\"\n  resource wall"
                ),
                1,
            )
            .replacen("    column gap=8:\n", "    column gap=8:\n      text mailSaid\n", 1);
        let app = app_of(&source);
        let mut window = app.open(&["north"]);
        window.act("signIn");
        for _ in 0..2 {
            let call = window.call();
            assert_eq!(call.account.as_deref(), Some("north"));
            let body = match call.path.as_str() {
                "/api/app/me" => r#"{"subject":"south"}"#,
                _ => reply,
            };
            call.answer("200 OK", "", body);
        }
        window.says("mailSaid", subject);
        window.rests();
        window.until(|w| w.node("Signed in as north"));
        assert!(window.node("Profile south").is_none());
        window.end();
    }
}

/// What a presenter with motion reads from the package of an app that shows `assets/still.png`.
pub(super) fn packaged(fixture: &fixture::Notebook) -> Answers {
    let root = fixture.data.path();
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/still.png"), fixture::DOT).unwrap();
    let config = &fixture.config;
    let (envelope, auth) = (config.envelope.clone(), config.auth.clone());
    let (app, plan) = api::account::describe(root, envelope, auth, false).unwrap();
    let package = api::encode(&app, &plan).unwrap();
    let (app, _) = api::account::decode_with_plan::<true>(&package).unwrap();
    Answers {
        images: app.images.clone(),
        catalogue: vector::decode(&app).unwrap(),
        ..Default::default()
    }
}

/// The page outside and the page of the account both show what the package holds, and both give
/// the player what moves.
#[test]
fn an_account_window_shows_packaged_pictures_and_motion() {
    let shown = r#"    column gap=8:
      image "assets/still.png" alt="Still" width=8 height=8
      svg viewBox="0 0 8 8" width=8 height=8:
        rect x=0 y=0 width=8 height=8
      button "Fades" press=home opacity=(signedIn ? 1 : 0.5) transition="opacity 1s"
"#;
    let source = fixture::NOTES.replacen("    column gap=8:\n", shown, 1);
    let fixture = fixture::notebook(&source).unwrap();
    let answers = packaged(&fixture);
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let authorize: Authorize = Arc::new(|step, _| north(step));
    let (input, mut pages, ended) =
        answering::<true>(&fixture, &store, authorize, false, |_| {}, answers);
    let whole = |frame: &Frame| {
        let controls = &frame.controls;
        controls.iter().any(|c| c.graphic.is_some())
            && controls.iter().any(|c| c.motion.is_some())
            && controls
                .iter()
                .filter_map(|c| c.photo.as_ref())
                .any(raster::Photo::ready)
    };
    let outside = wait_for(&input, &mut pages, whole);
    input.send(Action::Presented(outside.receipt.id)).unwrap();
    input
        .send(Action::Press(target(&outside, "Sign in").unwrap()))
        .unwrap();
    wait_for(&input, &mut pages, |f| {
        target(f, "Sign out").is_some() && whole(f)
    });
    input.send(Action::End).unwrap();
    ended().unwrap();
}
