//! An app's `exact:http` import, bound under the `net.fetch` lines its bytecode carries and
//! sending only while an action's `send` runs its declared operation.
use exact_engine_api::{reply_authority::ReplyEpoch, Call, CapabilityInfo, Recovery, Reply};
use exact_js_api::EngineConfig;
use exact_js_ibex::{IbexAppCarrier, JsHttpTransport};
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{TypeKind, Value};
use exact_service_http::{CarrierError, HttpCalls, HttpRequest, HttpResponse, HttpTransport};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(unix)]
#[path = "carrier_http/download.rs"]
mod download;
#[cfg(unix)]
#[path = "carrier_http/upload.rs"]
mod upload;

#[derive(Default)]
struct Recorded {
    requests: Mutex<Vec<HttpRequest>>,
    resolutions: Mutex<Vec<String>>,
}

const SHORT_LIMIT: Duration = Duration::from_millis(300);

const COOKIES: [&str; 2] = ["a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT", "b=2"];

/// Every byte value, so a lossy text conversion anywhere on the way changes it.
fn every_byte() -> Vec<u8> {
    (0..=255).collect()
}

impl HttpTransport for Recorded {
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        self.resolutions.lock().unwrap().push(host.to_owned());
        if let Ok(ip) = host.trim_matches(['[', ']']).parse() {
            return Ok(vec![ip]);
        }
        let home = host.starts_with("speaker.");
        let ip = if home {
            [192, 168, 1, 7]
        } else {
            [93, 184, 216, 34]
        };
        Ok(vec![IpAddr::from(ip)])
    }
    fn send_hop(
        &self,
        req: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        self.requests.lock().unwrap().push(req.clone());
        if req.url.ends_with("/slow/blob") {
            std::thread::sleep(2 * SHORT_LIMIT);
        }
        if !req.url.ends_with("/blob") {
            return Ok(HttpResponse {
                status: 200,
                headers: vec![("content-type".into(), "text/plain".into())],
                body: Box::new(std::io::Cursor::new(b"hello".to_vec())),
            });
        }
        let trace = req.headers.iter().find(|(n, _)| n == "x-trace");
        Ok(HttpResponse {
            status: 201,
            headers: vec![
                ("Content-Type".into(), "application/octet-stream".into()),
                (
                    "X-Echo".into(),
                    trace.map_or(String::new(), |(_, v)| v.clone()),
                ),
                ("x-echo".into(), "second".into()),
                ("Set-Cookie".into(), COOKIES[0].into()),
                ("set-cookie".into(), COOKIES[1].into()),
            ],
            body: Box::new(std::io::Cursor::new(every_byte())),
        })
    }
}

impl JsHttpTransport for Recorded {}

/// `label` is a resource read; `save` is the operation an action sends. A top-level request
/// runs on every evaluation of the module.
const SOURCE: &str = r#"import { fetch } from "exact:http";
const service = { fetch };
function request(...args) { return Reflect.get(service, ["fe", "tch"].join(""))(...args); }
let opened = "unsent";
try { opened = request("https://api.example.test/opened", "POST", "opened"); } catch (e) { opened = e.reason; }
function label() { return "label:" + opened; }
async function save(url) {
    await null;
    try { return request(url, "POST", "saved"); }
    catch (e) { return "refused:" + e.reason + (e.message === "capability denied" ? "" : ": " + e.message); }
}
function sneak(url) {
    try { return fetch(url); } catch (e) { return "refused:" + e.reason; }
}
function upload(url) {
    const bytes = new Uint8Array(4096);
    for (let i = 0; i < bytes.length; i++) bytes[i] = (i * 31) & 255;
    const headers = { Authorization: "Bearer t", "Content-Type": "application/octet-stream", "x-trace": "abc", "x-tab": "a\tb" };
    try {
        const r = request(url, { method: "PUT", headers, body: bytes });
        if (!Object.isFrozen(r) || !Object.isFrozen(r.headers) || !Object.isFrozen(r.setCookies)) return "mutable response";
        return [r.status, r.headers["content-type"], r.headers["x-echo"], ...r.setCookies, new Uint8Array(r.body).join(",")].join("|");
    } catch (e) { return "refused:" + (e.reason || e.message); }
}
function parts(url) {
    const bytes = new Uint8Array([1, 128, 255, 4]);
    function refuses(bodies) {
        for (const body of bodies) {
            try { fetch(url, { method: "POST", body }); }
            catch (e) { if (e instanceof TypeError) continue; throw e; }
            throw new Error("sent an unreadable body");
        }
    }
    try { fetch(url, { method: "POST", body: bytes, exactTimeout: 500 }); return "sent without its deadline"; }
    catch (e) { if (!String(e.message).startsWith("exactTimeout needs a source")) throw e; }
    try {
        for (const body of [bytes.buffer, bytes.subarray(1, 3), new DataView(bytes.buffer, 2, 1), "é", "語🌐"]) {
            fetch(url, { method: "POST", body });
        }
        const buffer = new ArrayBuffer(12, { maxByteLength: 16 });
        new Uint8Array(buffer).set(bytes, 4);
        const words = new Uint16Array(buffer, 4);
        const data = new DataView(buffer, 4);
        const fixed = new Int32Array(buffer, 4, 1);
        fetch(url, { method: "POST", body: fixed });
        const four = new DataView(buffer, 4, 4);
        buffer.resize(7);
        refuses([fixed, four]);
        for (const body of [words, data]) fetch(url, { method: "POST", body });
        buffer.resize(8);
        fetch(url, { method: "POST", body: words });
        fetch(url, { method: "POST", body: new ArrayBuffer(0) });
        const whole = new DataView(buffer);
        buffer.transfer();
        refuses([buffer, fixed, words, whole]);
        return "sent";
    } catch (e) { return e.message; }
}
function spoof(url) {
    for (const headers of [
        { "Content-Length": "5" }, { "Transfer-Encoding": "chunked" }, { Connection: "close" },
        { "Keep-Alive": "timeout=1" }, { TE: "trailers" }, { Trailer: "Digest" },
        { Upgrade: "h2c" }, { Expect: "100-continue" }, { "": "v" }, { "bad name": "v" },
        { x: "a\rb" }, { x: "a\nb" }, { x: "a\0b" }, { x: "a\x01b" }, { x: "a\x7fb" }, { x: 1 }
    ]) {
        try { fetch(url, { headers }); return "sent " + JSON.stringify(headers); }
        catch (e) { if (!(e instanceof TypeError)) return "unexpected: " + e.message; }
    }
    try { return "" + fetch(url, { headers: { Host: "other.example.test" } }).status; }
    catch (e) { return "refused:" + (e.reason || e.message); }
}
export { label, save, sneak, upload, parts, spoof };"#;

fn carrier(grants: &[&str]) -> (IbexAppCarrier, Arc<Recorded>) {
    carrier_with(grants, EngineConfig::default())
}

fn carrier_with(grants: &[&str], config: EngineConfig) -> (IbexAppCarrier, Arc<Recorded>) {
    let mut b = PlanBuilder::new(0, 0);
    let text = b.primitive(TypeKind::String);
    b.source("label", &[], text);
    b.source("save", &[text], text);
    b.source("sneak", &[text], text);
    b.source("upload", &[text], text);
    b.source("parts", &[text], text);
    b.source("spoof", &[text], text);
    let maybe = b.option(text);
    let none = b.constant(&Value::Option(None));
    let url = b.str("https://api.example.test/items");
    // Leave `label` and `sneak` outside the set of operations an action sends.
    for (mutation, name) in [
        ("saved", "save"),
        ("uploaded", "upload"),
        ("sent", "parts"),
        ("spoofed", "spoof"),
    ] {
        let slot = b.slot(mutation, maybe, none);
        let target = b.mutation(mutation, slot, text);
        let source = b.str(name);
        let mut send = Asm::new();
        send.op(exact_plan::Opcode::Str, &[exact_plan::asm::Arg::Str(url)])
            .send(target, source, 1);
        let send = b.code(send);
        b.action(name, &[], &[], send);
    }
    let plan = b.finish().unwrap();
    let range = SOURCE.rfind("export {").unwrap()..SOURCE.len();
    let bindings = ["label", "save", "sneak", "upload", "parts", "spoof"]
        .map(|n| (n.to_owned(), n.to_owned()));
    let input = exact_js_ibex_compile::BundleInput::admit(SOURCE, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let module =
        exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let lines: Vec<String> = grants.iter().map(|g| g.to_string()).collect();
    let bytes = module.with_fetch_grants(&lines).bytes;
    let transport = Arc::new(Recorded::default());
    let carrier = IbexAppCarrier::from_plan(plan, bytes, config)
        .unwrap()
        .with_http_transport(transport.clone())
        .unwrap();
    (carrier, transport)
}

/// A call the engine issued for `target`, the resource or mutation it answers.
fn issued(target: &str, source: &str, args: Vec<Value>) -> Call<CapabilityInfo> {
    Call {
        capability: ReplyEpoch::default().issue_for_owner(1, 2, 3).0,
        target: target.into(),
        source: source.into(),
        args: Value::list(args).to_bytes(),
    }
}

fn call(carrier: &mut IbexAppCarrier, target: &str, source: &str, args: Vec<Value>) -> String {
    let call = issued(target, source, args);
    let Reply::Called(Ok(reply)) = carrier.answer(&call, call.capability.kind()) else {
        panic!("{source} gave no value");
    };
    Value::from_bytes(&reply)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

/// Module evaluation and an export no action sends find the gate shut: zero requests, even
/// for a call issued for the sent mutation.
#[test]
fn loading_the_module_and_an_unrelated_export_send_nothing() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    assert_eq!(
        call(&mut carrier, "label", "label", vec![]),
        "label:outside_grant"
    );
    let url = Value::str("https://api.example.test/items");
    assert_eq!(
        call(&mut carrier, "saved", "sneak", vec![url]),
        "refused:outside_grant"
    );
    assert!(transport.requests.lock().unwrap().is_empty());
    assert!(transport.resolutions.lock().unwrap().is_empty());
}

/// The operation an action sends makes exactly its own request, and only to a granted origin.
#[test]
fn the_declared_operation_sends_exactly_one_request() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let granted = Value::str("https://api.example.test/items");
    assert_eq!(call(&mut carrier, "saved", "save", vec![granted]), "hello");
    let other = Value::str("https://other.example.test/items");
    assert_eq!(
        call(&mut carrier, "saved", "save", vec![other]),
        "refused:outside_grant: capability denied. Add `net.fetch https://other.example.test` to `grants`, or `net.fetch https:` for every public HTTPS server"
    );
    let seen = transport.requests.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(*transport.resolutions.lock().unwrap(), ["api.example.test"]);
    assert_eq!(seen[0].method.as_str(), "POST");
    assert_eq!(seen[0].url, "https://api.example.test/items");
}

/// An app can admit a whole domain, or every server of a scheme.
#[test]
fn one_grant_admits_a_domain_or_every_server() {
    let item = |host: &str| Value::str(&format!("https://{host}/items"));
    for (grant, admitted, refused) in [
        (
            "net.fetch https://*.example.test",
            &["a.example.test", "b.c.example.test"][..],
            &["example.test", "example.test.evil.test"][..],
        ),
        (
            "net.fetch https:",
            &[
                "a.example.test:8443",
                "other.test",
                "93.184.216.34",
                "[2606:4700::1]",
            ],
            &["100.64.0.1", "[::1]"],
        ),
    ] {
        let (mut carrier, transport) = carrier(&[grant]);
        for host in admitted {
            assert_eq!(
                call(&mut carrier, "saved", "save", vec![item(host)]),
                "hello",
                "{grant} {host}"
            );
        }
        for host in refused {
            let reply = call(&mut carrier, "saved", "save", vec![item(host)]);
            assert!(reply.starts_with("refused:outside_grant"), "{grant} {host}");
        }
        assert_eq!(transport.requests.lock().unwrap().len(), admitted.len());
    }
}

/// The app's grant names the device, and the refusal names the grant for the place it is in.
#[test]
fn a_refused_local_address_names_the_missing_grant() {
    let speaker = |domain: &str| format!("https://speaker.{domain}:1400");
    let device = speaker("example.test");
    let (mut carrier, transport) = carrier(&[&format!("net.fetch {device}")]);
    let mut save = |url: &str| call(&mut carrier, "saved", "save", vec![Value::str(url)]);
    assert_eq!(
        save(&device),
        "refused:outside_grant: the address is on the local network. Add `net.fetch local-network` to `grants`"
    );
    assert!(save("https://lamp.example.test:1400")
        .contains("Add `net.fetch https://lamp.example.test:1400` to `grants`"));
    assert_eq!(
        save(&speaker("local")),
        "refused:outside_grant: capability denied. Add `net.fetch local-network` to `grants`"
    );
    assert_eq!(transport.resolutions.lock().unwrap().len(), 1);
    assert!(transport.requests.lock().unwrap().is_empty());
}

#[test]
fn a_local_ip_can_be_granted_on_its_own() {
    let (mut denied, _) = carrier(&["net.fetch https://api.example.test"]);
    for url in [
        "http://[fd00::7]:1400",
        "https://[fd00::7]",
        "http://169.254.3.4",
    ] {
        let grant = format!("net.fetch {url}");
        let save = |c: &mut IbexAppCarrier| call(c, "saved", "save", vec![Value::str(url)]);
        assert_eq!(
            save(&mut denied),
            format!("refused:outside_grant: capability denied. Add `{grant}` to `grants`, or `net.fetch local-network` for the local network")
        );
        let (mut admitted, _) = carrier(&[&grant]);
        assert_eq!(save(&mut admitted), "hello");
    }
}

#[test]
fn a_public_ip_can_also_use_the_scheme_grant() {
    let (mut carrier, _) = carrier(&["net.fetch https://api.example.test"]);
    for url in ["https://93.184.216.34", "https://[2606:4700::1]:8443"] {
        let reply = call(&mut carrier, "saved", "save", vec![Value::str(url)]);
        assert_eq!(reply, format!("refused:outside_grant: capability denied. Add `net.fetch {url}` to `grants`, or `net.fetch https:` for every public HTTPS server"));
    }
}

/// A refusal suggests no line that would leave the request refused.
#[test]
fn a_refusal_suggests_only_lines_that_admit_the_request() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    for (url, answer) in [
        (
            "http://other.example.test",
            ": capability denied. Use HTTPS for other.example.test. Plain HTTP needs a local name and a local address",
        ),
        (
            "http://127.0.0.1:8080",
            ": capability denied. Add `net.fetch http://127.0.0.1:8080` to `grants`",
        ),
        (
            "https://[::1]",
            ": capability denied. Add `net.fetch https://[::1]` to `grants`",
        ),
        (
            "https://100.64.0.1",
            ": capability denied. Add `net.fetch https://100.64.0.1` to `grants`",
        ),
        (
            "https://a.localhost",
            ": capability denied. Use a loopback IP in the URL and grant that origin with `net.fetch`",
        ),
        (
            "http://localhost",
            ": capability denied. Use a loopback IP in the URL and grant that origin with `net.fetch`",
        ),
        ("http://169.254.169.254", ""),
        ("https://169.254.169.254", ""),
        ("https://100.100.100.200", ""),
        ("https://[::ffff:100.100.100.200]", ""),
        ("https://[::169.254.169.254]", ""),
    ] {
        assert_eq!(
            call(&mut carrier, "saved", "save", vec![Value::str(url)]),
            format!("refused:outside_grant{answer}"),
            "{url}"
        );
    }
    assert!(transport.requests.lock().unwrap().is_empty());
}

/// The limit stops a script that never ends. A server may take longer to answer.
#[test]
fn a_slow_server_does_not_use_up_the_scripts_time() {
    let config = EngineConfig {
        runaway_timeout_ms: SHORT_LIMIT.as_millis() as u64,
        ..Default::default()
    };
    let (mut carrier, _) = carrier_with(&["net.fetch https://api.example.test"], config);
    let url = Value::str("https://api.example.test/slow/blob");
    let reply = call(&mut carrier, "uploaded", "upload", vec![url]);
    assert!(reply.starts_with("201|"), "{reply}");
}

/// The mutation keeps permission across a microtask. A direct call has no issued target.
#[test]
fn a_local_call_runs_the_declared_operation() {
    let (carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    let issued = issued("saved", "save", vec![url]);
    let mut call = carrier.start_local_answer(&issued, issued.capability.kind());
    let reply = call.take_reply().expect("settles after await");
    let Reply::Called(Ok(bytes)) = reply else {
        panic!("{reply:?}");
    };
    assert_eq!(Value::from_bytes(&bytes).unwrap().as_str(), Some("hello"));
    let mut direct = carrier.start_local_call("save", &issued.args);
    assert_eq!(
        direct.take_reply(),
        Some(Reply::Called(Ok(
            Value::str("refused:outside_grant").to_bytes()
        )))
    );
    assert_eq!(transport.requests.lock().unwrap().len(), 1);
}

/// Without `net.fetch` lines the module cannot load the capability, so no request goes out.
#[test]
fn a_module_without_fetch_grants_has_no_http_capability() {
    let (mut carrier, transport) = carrier(&[]);
    let args = Value::list(vec![Value::str("https://api.example.test/items")]).to_bytes();
    let err = carrier.invoke_bytes("save", &args).unwrap_err().to_string();
    assert!(err.contains("fetch"), "{err}");
    assert!(transport.requests.lock().unwrap().is_empty());
    assert!(transport.resolutions.lock().unwrap().is_empty());
}

/// The options form sends its method, headers and binary body unchanged, and reads the
/// status, the response headers (by lowercase name) and a body that is not valid UTF-8.
#[test]
fn the_options_form_carries_headers_and_bytes_both_ways() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/blob");
    let every: Vec<String> = every_byte().iter().map(u8::to_string).collect();
    assert_eq!(
        call(&mut carrier, "uploaded", "upload", vec![url]),
        format!(
            "201|application/octet-stream|abc, second|{}|{}",
            COOKIES.join("|"),
            every.join(",")
        )
    );
    let seen = transport.requests.lock().unwrap();
    let [req] = seen.as_slice() else {
        panic!("{} requests", seen.len());
    };
    assert_eq!(req.method.as_str(), "PUT");
    let headers = [
        ("Authorization", "Bearer t"),
        ("Content-Type", "application/octet-stream"),
        ("x-trace", "abc"),
        ("x-tab", "a\tb"),
    ]
    .map(|(n, v)| (n.to_owned(), v.to_owned()));
    assert_eq!(req.headers, headers);
    let sent: Vec<u8> = (0..4096u32).map(|i| (i * 31) as u8).collect();
    assert_eq!(req.body, sent);
}

#[test]
fn a_view_sends_only_the_selected_bytes() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    assert_eq!(call(&mut carrier, "sent", "parts", vec![url]), "sent");
    let seen = transport.requests.lock().unwrap();
    let bodies: Vec<_> = seen.iter().map(|req| req.body.as_slice()).collect();
    assert_eq!(
        bodies,
        [
            &[1, 128, 255, 4][..],
            &[128, 255],
            &[255],
            "é".as_bytes(),
            "語🌐".as_bytes(),
            &[1, 128, 255, 4],
            &[1, 128],
            &[1, 128, 255],
            &[1, 128, 255, 0],
            &[],
        ]
    );
}

/// A header the transport owns is refused before any request leaves, as is an origin
/// outside the grants in the options form.
#[test]
fn a_transport_header_and_an_ungranted_origin_send_nothing() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    let refused = call(&mut carrier, "spoofed", "spoof", vec![url]);
    assert!(
        refused.starts_with("refused:") && refused.contains("host"),
        "{refused}"
    );
    let other = Value::str("https://other.example.test/blob");
    assert_eq!(
        call(&mut carrier, "uploaded", "upload", vec![other]),
        "refused:outside_grant"
    );
    assert!(transport.requests.lock().unwrap().is_empty());
    assert!(transport.resolutions.lock().unwrap().is_empty());
}

#[test]
fn replaying_a_durable_send_never_issues_http() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    let denied = Reply::Called(Ok(Value::str("refused:outside_grant").to_bytes()));
    for recovery in [Recovery::Idempotent, Recovery::Unknown] {
        let mut send = issued("saved", "save", vec![url.clone()]);
        send.capability = ReplyEpoch::default().issue_durable(1, 2, 3, recovery).0;
        let ordinary = carrier.answer(&send, send.capability.kind());
        let replay = carrier
            .start_local_answer(&send, send.capability.kind())
            .take_reply();
        let requests = transport.requests.lock().unwrap();
        assert!(requests.is_empty(), "{recovery:?} sent {requests:?}");
        assert_eq!(ordinary, denied);
        assert_eq!(replay.as_ref(), Some(&denied));
    }
}

/// Starts each hop as a host's sender does, and never answers it.
struct Unanswered {
    calls: std::sync::Weak<HttpCalls<()>>,
    sent: std::sync::mpsc::Sender<()>,
}

impl HttpTransport for Unanswered {
    fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        Ok(vec![Ipv4Addr::new(93, 184, 216, 34).into()])
    }

    fn send_hop(
        &self,
        _: &HttpRequest,
        _: IpAddr,
        reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        let (task, events) = std::sync::mpsc::sync_channel(1);
        let hop = HttpCalls::start(&self.calls, || task, |_| self.sent.send(()).unwrap())
            .map_err(CarrierError::Transport)?;
        hop.response(events, reserve)
    }
}

impl JsHttpTransport for Unanswered {}

/// The time limit does not count the wait, so a reset or a closed session has to end it.
#[test]
fn a_reset_ends_a_function_that_waits_in_fetch() {
    use std::sync::mpsc::channel;

    for close in [false, true] {
        let owner = Arc::new(HttpCalls::default());
        owner.issue(1, ());
        let calls = Arc::downgrade(&owner);
        let (sent, waits) = channel();
        let (ended, end) = channel();
        std::thread::spawn(move || {
            HttpCalls::enter(&calls, 1);
            let (carrier, _) = carrier(&["net.fetch https://api.example.test"]);
            let transport = Arc::new(Unanswered { calls, sent });
            let mut carrier = carrier.with_http_transport(transport).unwrap();
            let url = Value::str("https://api.example.test/items");
            let reply = call(&mut carrier, "uploaded", "upload", vec![url]);
            ended.send(reply).unwrap();
        });
        let bound = Duration::from_secs(20);
        waits.recv_timeout(bound).expect("the request leaves");
        assert!(end.try_recv().is_err());
        if close {
            drop(owner);
        } else {
            owner.retain(|_| false);
        }
        let reply = end.recv_timeout(bound).expect("the function ends");
        assert!(reply.starts_with("refused:"), "{reply}");
    }
}

#[test]
fn seeded_actor_shares_one_fetch_and_rejects_late_replies() {
    use exact_js_api::ExecutionMode;
    use exact_js_ibex::IbexActorRuntime;
    let mut plan = PlanBuilder::new(0, 0);
    let text = plan.primitive(TypeKind::String);
    plan.source("session", &[text], text);
    let source = r#"import { fetch } from "exact:http";
let rotation, count = 0;
try { fetch("https://api.example.test/open", {}); } catch {}
async function rotate(url) {
    const headers = {Authorization:"Bearer demo"};
    const r = await fetch(url, {method:"POST", headers, body:new Uint8Array([0,255])});
    return [++count, r.status, r.headers["content-type"], new Uint8Array(r.body)[255]].join("/");
}
async function session(url) {
    if (!rotation) rotation = rotate(url).finally(() => { rotation = undefined; });
    try { return await rotation; } catch (e) { return e.reason || e.message; }
}
export { session };"#;
    let range = source.rfind("export").unwrap()..source.len();
    let names = [("session".into(), "session".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &names)
        .unwrap()
        .with_http();
    let code = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch https://api.example.test".into()]);
    let transport = Arc::new(Recorded::default());
    let app = IbexAppCarrier::from_plan(plan.finish().unwrap(), code.bytes, Default::default())
        .unwrap()
        .with_http_transport(transport.clone())
        .unwrap();
    let mut actor =
        IbexActorRuntime::new(Default::default(), 0, ExecutionMode::StatefulActor, []).unwrap();
    actor.enable_http();
    let start = |actor: &mut IbexActorRuntime, url: &str| {
        let args = Value::list(vec![Value::str(url)]).to_bytes();
        actor
            .start_local_call(&actor.instance(), &app, "session", &args)
            .unwrap()
    };
    let allowed = "https://api.example.test/blob";
    let first = start(&mut actor, allowed);
    let pending = actor.take_fetch().unwrap();
    let second = start(&mut actor, allowed);
    assert!(actor.take_replies().is_empty());
    let answer = |s: &str| Reply::Called(Ok(Value::str(s).to_bytes()));
    assert!(actor.take_fetch().is_none());
    actor.complete_fetch(pending.send(transport.clone()));
    let ok = answer("1/201/application/octet-stream/255");
    assert_eq!(
        actor.take_replies(),
        [(first, ok.clone()), (second, ok.clone())]
    );
    {
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].body, [0, 255]);
        assert_eq!(
            requests[0].headers,
            [("Authorization".into(), "Bearer demo".into())]
        );
    }
    let denied = start(&mut actor, "https://outside.example.test");
    actor.complete_fetch(actor.take_fetch().unwrap().send(transport.clone()));
    assert_eq!(actor.take_replies(), [(denied, answer("outside_grant"))]);
    assert_eq!(transport.resolutions.lock().unwrap().len(), 1);

    let next = start(&mut actor, allowed);
    actor.complete_fetch(actor.take_fetch().unwrap().send(transport.clone()));
    assert_eq!(
        actor.take_replies(),
        [(next, answer("2/201/application/octet-stream/255"))]
    );

    start(&mut actor, allowed);
    let late = actor.take_fetch().unwrap().send(transport.clone());
    actor.retire();
    assert!(matches!(
        actor.take_replies().as_slice(),
        [(_, Reply::Called(Err(_)))]
    ));
    let fresh = start(&mut actor, allowed);
    actor.complete_fetch(late);
    assert!(actor.take_replies().is_empty());
    actor.complete_fetch(actor.take_fetch().unwrap().send(transport));
    assert_eq!(actor.take_replies(), [(fresh, ok)]);
}

/// Answers with the last part of the path, or with as many bytes as it says. Below `/cookies/`
/// it adds 200 cookies.
struct Echo;

impl HttpTransport for Echo {
    fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))])
    }
    fn send_hop(
        &self,
        req: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        let name = req.url.rsplit('/').next().unwrap();
        let body = match name.strip_prefix("bytes-") {
            Some(length) => vec![b'x'; length.parse().unwrap()],
            None => name.into(),
        };
        let cookie = ("set-cookie".to_owned(), "c".repeat(200));
        let cookies = if req.url.contains("/cookies/") {
            200
        } else {
            0
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![cookie; cookies],
            body: Box::new(std::io::Cursor::new(body)),
        })
    }
}

impl JsHttpTransport for Echo {}

/// An actor whose `get(name)` answers with the length and first byte of the reply to `name`.
fn getter(
    config: EngineConfig,
) -> (
    exact_js_ibex::IbexActorRuntime,
    impl Fn(&mut exact_js_ibex::IbexActorRuntime, &str) -> exact_js_ibex::actor::ActorTicket,
) {
    let source = r#"import { fetch } from "exact:http";
const kept = [];
async function get(name) {
    try {
        const { body } = await fetch("https://api.example.test/" + name, {});
        if (name.startsWith("bytes")) kept.push(body);
        return name + ":" + body.byteLength + String.fromCharCode(new Uint8Array(body)[0]);
    } catch (e) { return e.name + ": " + e.message; }
}
export { get };"#;
    actor_get(config, source)
}

fn actor_get(
    config: EngineConfig,
    source: &str,
) -> (
    exact_js_ibex::IbexActorRuntime,
    impl Fn(&mut exact_js_ibex::IbexActorRuntime, &str) -> exact_js_ibex::actor::ActorTicket,
) {
    use exact_js_api::ExecutionMode;
    let mut plan = PlanBuilder::new(0, 0);
    let text = plan.primitive(TypeKind::String);
    plan.source("get", &[text], text);
    let range = source.rfind("export").unwrap()..source.len();
    let names = [("get".into(), "get".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &names)
        .unwrap()
        .with_http();
    let code = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch https://api.example.test".into()]);
    let app = IbexAppCarrier::from_plan(plan.finish().unwrap(), code.bytes, config.clone())
        .unwrap()
        .with_http_transport(Arc::new(Echo))
        .unwrap();
    let mode = ExecutionMode::StatefulActor;
    let mut actor = exact_js_ibex::IbexActorRuntime::new(config, 0, mode, []).unwrap();
    actor.enable_http();
    let start = move |actor: &mut exact_js_ibex::IbexActorRuntime, name: &str| {
        let args = Value::list(vec![Value::str(name)]).to_bytes();
        let instance = actor.instance();
        actor
            .start_local_call(&instance, &app, "get", &args)
            .unwrap()
    };
    (actor, start)
}

#[test]
fn seeded_actor_has_eight_requests_out_and_takes_their_replies_in_any_order() {
    let (mut actor, start) = getter(Default::default());
    let answer = |s: &str| Reply::Called(Ok(Value::str(s).to_bytes()));
    let send = |fetch: exact_js_ibex::actor::http::Fetch| fetch.send(Arc::new(Echo));
    let names = ["a", "bb", "ccc", "d", "ee", "fff", "g", "hh"];
    let mut out: Vec<_> = names
        .iter()
        .map(|name| {
            let ticket = start(&mut actor, name);
            (*name, ticket, actor.take_fetch().unwrap())
        })
        .collect();
    let ninth = start(&mut actor, "ninth");
    let full = "TypeError: dataActor has 8 requests out. Await one before starting another";
    assert_eq!(actor.take_replies(), [(ninth, answer(full))]);
    assert!(actor.take_fetch().is_none());

    // A reply settles its own request, and its place can be taken again.
    let (_, last, fetch) = out.pop().unwrap();
    actor.complete_fetch(send(fetch));
    assert_eq!(actor.take_replies(), [(last, answer("hh:2h"))]);
    let ticket = start(&mut actor, "iiii");
    out.push(("iiii", ticket, actor.take_fetch().unwrap()));
    while let Some((name, ticket, fetch)) = out.pop() {
        actor.complete_fetch(send(fetch));
        let expected = format!("{name}:{}{}", name.len(), &name[..1]);
        assert_eq!(actor.take_replies(), [(ticket, answer(&expected))]);
    }

    // Retiring the actor ends all of them, and none of their replies reaches the next one.
    let old = [start(&mut actor, "a"), start(&mut actor, "bb")];
    let late: Vec<_> = std::iter::from_fn(|| actor.take_fetch())
        .map(send)
        .collect();
    assert_eq!(late.len(), 2);
    actor.retire();
    let ended = actor.take_replies();
    assert_eq!(
        ended.iter().map(|(t, _)| t).collect::<Vec<_>>(),
        [&old[0], &old[1]]
    );
    let fresh = start(&mut actor, "ccc");
    late.into_iter()
        .for_each(|reply| actor.complete_fetch(reply));
    assert!(actor.take_replies().is_empty());
    actor.complete_fetch(send(actor.take_fetch().unwrap()));
    assert_eq!(actor.take_replies(), [(fresh, answer("ccc:3c"))]);
}

#[test]
fn an_actor_reply_that_does_not_fit_beside_another_fails_alone() {
    let run = |names: [&str; 3]| {
        let config = EngineConfig {
            memory_limit_bytes: 4 << 20,
            ..Default::default()
        };
        let (mut actor, start) = getter(config);
        for name in names {
            start(&mut actor, name);
        }
        let fetches: Vec<_> = std::iter::from_fn(|| actor.take_fetch()).collect();
        for fetch in fetches {
            actor.complete_fetch(fetch.send(Arc::new(Echo)));
        }
        actor.take_replies().into_iter().map(|(_, reply)| reply)
    };
    let answers = |all: [&str; 3]| all.map(|s| Reply::Called(Ok(Value::str(s).to_bytes())));
    let is_too_large = |reply: &Reply| match reply {
        Reply::Called(Ok(bytes)) => {
            Value::from_bytes(bytes).ok().and_then(|v| {
                let text = v.as_str()?;
                let rest = text.strip_prefix("RangeError: the reply is larger than the ")?;
                let number = rest.strip_suffix(" bytes the app can take now")?;
                Some(number.parse::<usize>().is_ok())
            }) == Some(true)
        }
        _ => false,
    };
    let kept: Vec<_> = run(["bytes-2500000", "bytes-2400000", "small"]).collect();
    assert_eq!(
        kept[0],
        Reply::Called(Ok(Value::str("bytes-2500000:2500000x").to_bytes()))
    );
    assert!(is_too_large(&kept[1]), "{:?}", kept[1]);
    assert_eq!(
        kept[2],
        Reply::Called(Ok(Value::str("small:5s").to_bytes()))
    );
    // The module drops these bodies, so the second has room once the first is reclaimed.
    let dropped = run(["a/bytes-2500000", "b/bytes-2400000", "small"]);
    let expected = answers([
        "a/bytes-2500000:2500000x",
        "b/bytes-2400000:2400000x",
        "small:5s",
    ]);
    assert_eq!(dropped.collect::<Vec<_>>(), expected);
    // Near the limit there can be room for the body but not for the objects around it.
    for path in ["bytes", "cookies/bytes"] {
        let beside = |size: usize| -> Vec<_> {
            run(["bytes-2500000", &format!("{path}-{size}"), "small"]).collect()
        };
        let (mut fits, mut refused) = (1_000_000, 2_000_000);
        while refused - fits > 1 {
            let size = (fits + refused) / 2;
            if is_too_large(&beside(size)[1]) {
                refused = size;
            } else {
                fits = size;
            }
        }
        for size in (fits - 4096..=fits).step_by(32) {
            let answers = beside(size);
            let alive = |reply: &Reply| matches!(reply, Reply::Called(Ok(_)));
            assert!(answers.iter().all(alive), "{size} of {fits}: {answers:?}");
        }
    }
}

#[test]
fn seeded_actor_reader_decodes_split_utf8_and_recovers_after_fatal_errors() {
    let decoder = include_str!("../../ts-build/src/stream-decoder.mjs")
        .split("export {")
        .next()
        .unwrap();
    let source = r#"
function get() {
    const d = new StreamingDecoder();
    const part = bytes => d.decode(new Uint8Array(bytes), {stream:true});
    const text = part([239]) + part([187,191,65,240,159,140]) + part([141,239,187,191,226]) + d.decode();
    const fatal = new StreamingDecoder("utf-8", {fatal:true});
    function recover(bad, good) {
        try { fatal.decode(new Uint8Array(bad), {stream:true}); return "accepted"; }
        catch(e) { if (!(e instanceof TypeError)) throw e; }
        return fatal.decode(new Uint8Array(good));
    }
    return text + recover([255,226],[65]) + recover([255],[239,187,191,66]);
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), &format!("{decoder}{source}"));
    let call = start(&mut actor, "");
    assert_eq!(
        actor.take_replies(),
        [(
            call,
            Reply::Called(Ok(Value::str("A🌍\u{feff}�AB").to_bytes()))
        )]
    );
}

#[test]
fn seeded_actor_reader_iterates_and_cancels_through_exact_fetch() {
    let fetch = include_str!("../../ts-build/src/exact-fetch.mjs").replacen("export ", "", 1);
    let source = r#"
async function get(mode) {
    const { body } = await fetch("https://api.example.test/bytes-65537");
    if (mode === "pending") {
        const reader = body.getReader();
        try { body.getReader(); return "two readers"; }
        catch (e) { if (!(e instanceof TypeError)) throw e; }
        const pending = reader.read();
        await reader.cancel();
        return (await pending).done && (await reader.read()).done ? "closed" : "late bytes";
    }
    if (mode === "cancel") {
        await body.cancel();
        return "closed";
    }
    if (mode === "return") {
        const result = await body[Symbol.asyncIterator]().return();
        return result.done && Object.hasOwn(result, "value") && result.value === undefined
            ? "closed" : "missing return value";
    }
    const sizes = [];
    for await (const chunk of body) {
        if (!(chunk instanceof Uint8Array)) return "wrong chunk type";
        sizes.push(chunk.length);
        if (mode === "break") break;
    }
    return sizes.join(",");
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), &format!("{fetch}{source}"));
    for (mode, reads, expected) in [
        ("all", 3, "65536,1"),
        ("break", 1, "65536"),
        ("pending", 0, "closed"),
        ("cancel", 0, "closed"),
        ("return", 0, "closed"),
    ] {
        let call = start(&mut actor, mode);
        let request = actor.take_fetch().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let owner = Arc::new(HttpCalls::default());
        let live = Arc::downgrade(&owner);
        let worker = std::thread::spawn(move || {
            request.dispatch(Arc::new(Echo), owner, |reply| tx.send(reply).unwrap())
        });
        // Deliver the head, then only the reads that finish before cancellation.
        for _ in 0..=reads {
            assert!(actor.take_replies().is_empty(), "{mode} finished early");
            actor.complete_fetch(rx.recv_timeout(Duration::from_secs(10)).unwrap());
        }
        let reply = Reply::Called(Ok(Value::str(expected).to_bytes()));
        assert_eq!(actor.take_replies(), [(call, reply)], "{mode}");
        assert!(live.upgrade().is_none(), "{mode} kept the request open");
        worker.join().unwrap();
        if mode == "pending" {
            actor.complete_fetch(rx.recv().expect("the cancelled read was in flight"));
            assert!(actor.take_replies().is_empty());
        }
        assert!(rx.try_recv().is_err(), "{mode} pulled an extra chunk");
    }
}

#[test]
fn seeded_actor_reader_holds_a_slot_and_reads_only_on_demand() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[derive(Default)]
    struct Count(Arc<AtomicUsize>);
    impl std::io::Read for Count {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.fetch_add(1, Ordering::Relaxed);
            buf.fill(42);
            Ok(buf.len())
        }
    }
    impl HttpTransport for Count {
        fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            Echo.resolve_ips(host)
        }
        fn send_hop(
            &self,
            req: &HttpRequest,
            _: IpAddr,
            _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
            assert!(req.streaming);
            Ok(HttpResponse {
                status: 200,
                headers: vec![],
                body: Box::new(Count(self.0.clone())),
            })
        }
    }
    let source = r#"import {fetch, readBody} from "exact:http";
let response;
async function get(name) {
    const url = "https://api.example.test/run";
    try {
        if (name === "open") { response = await fetch(url, {}, true); return "open"; }
        if (name === "timeout") await fetch(url, {exactTimeout: 100}, true);
        if (name === "file") await fetch(url, {exactBodyTo:"app:/data/out"}, true);
        if (name === "pull") return "" + (await readBody(response)).byteLength;
        if (name === "guess") { readBody(1, true); return "done"; }
        await fetch(url, {});
        return "whole";
    } catch(e) { return e.message; }
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), source);
    let answer = |s: &str| Reply::Called(Ok(Value::str(s).to_bytes()));
    let timeout = start(&mut actor, "timeout");
    assert_eq!(
        actor.take_replies(),
        [(timeout, answer("Use exact:http for exactTimeout"))]
    );
    let file = start(&mut actor, "file");
    assert_eq!(
        actor.take_replies(),
        [(
            file,
            answer("exact:fetch cannot write exactBodyTo. Use exact:http")
        )]
    );
    let local = start(&mut actor, "open");
    actor.complete_fetch(actor.take_fetch().unwrap().send(Arc::new(Echo)));
    assert_eq!(
        actor.take_replies(),
        [(
            local,
            answer("Run exact:fetch in a Linux app, a standalone Android app or a standalone Apple development app")
        )]
    );

    let open = start(&mut actor, "open");
    let request = actor.take_fetch().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let count = Arc::new(Count::default());
    let transport = count.clone();
    let owner = Arc::new(HttpCalls::default());
    let live = Arc::downgrade(&owner);
    let worker = std::thread::spawn(move || {
        request.dispatch(transport, owner, |reply| tx.send(reply).unwrap())
    });
    let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    actor.complete_fetch(next());
    assert_eq!(actor.take_replies(), [(open, answer("open"))]);
    for _ in 0..7 {
        start(&mut actor, "whole");
    }
    let ninth = start(&mut actor, "whole");
    assert_eq!(
        actor.take_replies(),
        [(
            ninth,
            answer("dataActor has 8 requests out. Await one before starting another")
        )]
    );
    let guess = start(&mut actor, "guess");
    assert_eq!(actor.take_replies(), [(guess, answer("done"))]);
    assert!(
        live.upgrade().is_some(),
        "a number cancelled another response"
    );
    let pull = start(&mut actor, "pull");
    actor.complete_fetch(next());
    assert_eq!(actor.take_replies(), [(pull, answer("65536"))]);
    actor.retire();
    assert!(live.upgrade().is_none());
    worker.join().unwrap();
    assert_eq!(count.0.load(Ordering::Relaxed), 1);
}

#[test]
fn a_wake_sends_only_from_its_handler_to_a_granted_origin() {
    let (carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let carrier = carrier.with_wake_http("save", transport.clone()).unwrap();
    let run = |source: &str, url: &str| {
        let args = Value::list(vec![Value::str(url)]).to_bytes();
        carrier
            .start_local_call(source, &args)
            .take_reply()
            .unwrap()
    };
    let refused = |why: &str| {
        let answer = format!("refused:outside_grant{why}");
        Reply::Called(Ok(Value::str(&answer).to_bytes()))
    };
    let granted = "https://api.example.test/items";
    assert_eq!(run("sneak", granted), refused(""));
    assert_eq!(
        run("save", "https://other.example.test/items"),
        refused(": capability denied. Add `net.fetch https://other.example.test` to `grants`, or `net.fetch https:` for every public HTTPS server")
    );
    assert_eq!(
        run("save", granted),
        Reply::Called(Ok(Value::str("hello").to_bytes()))
    );
    let requests = transport.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, granted);
}

#[test]
fn an_update_requires_the_installed_http_binding() {
    let (carrier, _) = carrier(&["net.fetch https://api.example.test"]);
    let bytes = carrier.bytecode();
    IbexAppCarrier::verify_update_load::<false, false>(bytes).unwrap_err();
    IbexAppCarrier::verify_update_load::<false, true>(bytes).unwrap_err();
    IbexAppCarrier::verify_update_load::<true, false>(bytes).unwrap();
    IbexAppCarrier::verify_update_load::<true, true>(bytes).unwrap();
}

#[test]
fn actor_timeout_retires_the_hop_and_discards_a_late_success() {
    struct Late(Arc<HttpCalls<()>>);
    impl HttpTransport for Late {
        fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            Echo.resolve_ips(host)
        }
        fn send_hop(
            &self,
            req: &HttpRequest,
            ip: IpAddr,
            reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            let owner = Arc::downgrade(&self.0);
            let _hop = HttpCalls::start(&owner, || tx, |_| {}).map_err(CarrierError::Transport)?;
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(3)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ));
            assert!(HttpCalls::start(&owner, || (), |_| {}).is_err());
            Echo.send_hop(req, ip, reserve)
        }
    }
    let source = r#"import { fetch } from "exact:http";
async function get(name) {
  try {
    await fetch("https://api.example.test/", {exactTimeout: Number(name)});
    return "ok";
  } catch (e) { return e.kind || "invalid"; }
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), source);
    for (ms, expected) in [
        ("0", "invalid"),
        ("1.5", "invalid"),
        ("30001", "invalid"),
        ("100", "Timeout"),
        ("30000", "ok"),
    ] {
        let ticket = start(&mut actor, ms);
        if expected != "invalid" {
            let owner = Arc::new(HttpCalls::default());
            owner.issue(0, ());
            let transport: Arc<dyn HttpTransport> = if expected == "ok" {
                Arc::new(Echo)
            } else {
                Arc::new(Late(owner.clone()))
            };
            actor
                .take_fetch()
                .unwrap()
                .dispatch(transport, owner, |reply| actor.complete_fetch(reply));
        }
        assert_eq!(
            actor.take_replies(),
            [(ticket, Reply::Called(Ok(Value::str(expected).to_bytes())))]
        );
        assert!(actor.take_fetch().is_none());
    }
}

struct Held(std::sync::mpsc::Sender<std::sync::mpsc::Sender<()>>);
impl HttpTransport for Held {
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let (release, held) = std::sync::mpsc::channel();
        self.0.send(release).unwrap();
        held.recv_timeout(Duration::from_secs(5)).unwrap();
        Echo.resolve_ips(host)
    }
    fn send_hop(
        &self,
        req: &HttpRequest,
        ip: IpAddr,
        reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        Echo.send_hop(req, ip, reserve)
    }
}
#[test]
fn a_timed_out_resolver_keeps_its_place_until_it_returns() {
    let source = r#"import { fetch } from "exact:http";
async function get(name) {
    try {
        await fetch("https://api.example.test/", {exactTimeout: 250});
        return "ok";
    } catch (e) { return e.kind || e.message; }
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), source);
    let ticket = start(&mut actor, "");
    let request = actor.take_fetch().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (sent, held) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        request.dispatch(Arc::new(Held(sent)), Arc::default(), |reply| {
            tx.send(reply).unwrap()
        });
    });
    let release = held.recv_timeout(Duration::from_secs(3)).unwrap();
    actor.complete_fetch(rx.recv_timeout(Duration::from_secs(3)).unwrap());
    let answer = |s: &str| Reply::Called(Ok(Value::str(s).to_bytes()));
    assert_eq!(actor.take_replies(), [(ticket, answer("Timeout"))]);
    for _ in 0..7 {
        start(&mut actor, "");
    }
    let ninth = start(&mut actor, "");
    let replies = actor.take_replies();
    release.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(
        replies,
        [(
            ninth,
            answer("dataActor has 8 requests out. Await one before starting another")
        )]
    );
    start(&mut actor, "");
    assert!(actor.take_replies().is_empty());
}

#[test]
fn scripted_actor_replies_follow_the_driver_clock() {
    let source = r#"import { fetch } from "exact:http";
async function get(name) {
    try {
        await fetch("https://api.example.test/", {exactTimeout: 100});
        return "ok";
    } catch (e) { return e.kind; }
}
export { get };"#;
    let (mut actor, start) = actor_get(Default::default(), source);
    let ticket = start(&mut actor, "");
    let request = actor.take_fetch().unwrap();
    let (sent, held) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || request.send(Arc::new(Held(sent))));
    let release = held.recv_timeout(Duration::from_secs(3)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    release.send(()).unwrap();
    actor.complete_fetch(worker.join().unwrap());
    assert_eq!(
        actor.take_replies(),
        [(ticket, Reply::Called(Ok(Value::str("ok").to_bytes())))]
    );
}
