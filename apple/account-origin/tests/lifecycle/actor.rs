use super::*;
use exact_plan::Value;

fn signed_out() -> (World, Host) {
    client("ios", "")
}

fn client(target: &str, fetch: &str) -> (World, Host) {
    let (world, ibc) = compiled_client(target, fetch);
    let mut host = world.begin_with_script(Some(ibc));
    host.settle();
    (world, host)
}

fn compiled_client(target: &str, fetch: &str) -> (World, Vec<u8>) {
    let mut world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let manifest = std::fs::read_to_string(root().join("apps/notes/release/app.json"))
        .unwrap()
        .replace("127.0.0.1:8787", &format!("127.0.0.1:{}", world.port))
        .replacen(
            '{',
            r#"{"dataActor":{"scope":"session-reset","sources":["visit","change"]},"#,
            1,
        );
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    let script = r#"
let count = 0
export function visit(draft: string) {
  return ++count
}
export function change(): number {
  count = 42
  return count
}
export function plain(): number { return 7 }
"#;
    let script = if fetch.is_empty() {
        script.to_owned()
    } else {
        let fetch = fetch.replace("PORT", &world.port.to_string());
        format!("{fetch}\nexport function plain(): number {{ return 7 }}")
    };
    std::fs::write(dir.path().join("app.ts"), script).unwrap();
    let source = source(world.port, false)
        .replace("  action signIn:", "  action restart:\n    nav = reset(nav, path(\"notes\"))\n    draftText = \"reset\"\n  action signIn:")
        .replace("        button \"Sign out\"", "        button \"Start over\" press=restart testId=\"restart\"\n        button \"Sign out\"")
        .replace("  resource account =", "  resource visits = visit(draftText) as shape number else empty()\n  resource account =")
        .replace("    column gap=8:", "    column gap=8:\n      text visits.toString()")
        .replace("  action restart:", r#"  state resetOnReply = false
  state received = 0
  mutation ordinary as shape number then replied
  mutation first as shape number then enqueue
  mutation second as shape number then resetOnly
  mutation changed as shape number
  derive status = match changed { case some(n) => n, case none => 0 }
  derive refused = match failure(visits) { case some(f) => f.message, case none => "" }
  derive outcome = match failure(changed) { case some(f) => f.message, case none => "" }
  action replied:
    received = match ordinary { case some(n) => n, case none => 0 }
    if resetOnReply:
      resetOnly()
  action together:
    send changed = change()
    resetOnly()
  action pair:
    send first = plain()
    send second = plain()
  action enqueue:
    send changed = change()
  action warm:
    draftText = "warm"
  action resetOnly:
    nav = reset(nav, path("notes"))
  action issue(automatic: bool):
    resetOnReply = automatic
    send ordinary = plain()
    send changed = change()
  action readAgain:
    draftText = "pending"
  action restart:"#)
        .replace("      button \"Sign in\"", r#"      text outcome
      text refused
      text received.toString()
      button "Together" press=together testId="together"
      button "Pair" press=pair testId="pair"
      button "Write" press=enqueue testId="write"
      button "Warm" press=warm testId="warm"
      button "Read" press=readAgain testId="read"
      button "Issue" press=issue(false) testId="issue"
      button "Automatic" press=issue(true) testId="automatic"
      button "Reset" press=resetOnly testId="reset"
      button "Sign in""#);
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let contract::PortCompiled::Collection(app) =
        contract::compile_path_ported_for_target(&path, target).unwrap()
    else {
        panic!()
    };
    let declarations = app
        .map
        .publication_declarations(app.plan.plan(), true, false)
        .unwrap()
        .unwrap();
    let sources = ["visit".into(), "change".into()];
    let ibc = exact_js_ts_build::calls::compile_app(
        dir.path(),
        &declarations.text,
        &["visit".into(), "change".into(), "plain".into()],
        false,
        &Default::default(),
        &sources,
    )
    .unwrap();
    world.app = app;
    (world, ibc)
}

#[test]
fn account_actor_survives_refresh_but_not_a_change_of_login() {
    for target in ["ios", "macos"] {
        login_changes(target);
    }
}

fn login_changes(target: &str) {
    let (world, mut host) = client(target, "");
    let check = |host: &mut Host, expected| {
        assert_eq!(
            host.engine().resource("visits"),
            Some(&Value::Number(expected))
        );
    };
    check(&mut host, 1.);
    host.carrier.hold.store(true, SeqCst);
    host.sign_in(ACCOUNTS[0]);
    // A held profile request lets settle return while a visit awaits the store lease.
    wait_value(&mut host, 1.);
    post(host.engine(), "draft", Some("north"));
    wait_value(&mut host, 2.);
    world.provider().expire_access();
    host.carrier.release();
    host.settle();
    assert_eq!(world.provider().refreshes(), 1);
    host.type_draft("after refresh");
    check(&mut host, 3.);
    host.press("restart");
    check(&mut host, 1.);
    host.type_draft("before sign-out");
    check(&mut host, 2.);
    host.press("sign-out");
    check(&mut host, 1.);
    host.sign_in(ACCOUNTS[1]);
    check(&mut host, 1.);
    assert_eq!(host.profile().as_deref(), Some(ACCOUNTS[1]));
    let sent = host.carrier.bearers();
    // Restarting asks for the profile again under the same login.
    assert_eq!(sent.len(), 4);
    assert_eq!(sent[1], sent[2]);
    assert!(sent[0] != sent[1] && !sent[..3].contains(&sent[3]));
}

fn queue_replies(host: &mut Host, button: &str) {
    host.press("warm");
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(2.)));
    post(host.engine(), button, None);
    // Issue the read in a later turn so it follows the mutation that can reset navigation.
    post(host.engine(), "read", None);
    // Each completed call wakes the host. Leave all three replies for one pump.
    let seen = host.signal.count();
    host.origin.pump();
    host.wait_after(seen + 2);
    assert_eq!(host.origin.outstanding(), 3);
}

#[test]
fn reset_with_three_pending_calls() {
    let (_world, mut host) = signed_out();
    queue_replies(&mut host, "issue");
    host.press("reset");
    check_reset(&mut host);
}

#[test]
fn reset_by_first_reply_in_one_pump() {
    let (_world, mut host) = signed_out();
    queue_replies(&mut host, "automatic");
    let epoch = host.engine().navigation_epoch();
    host.origin.pump();
    assert_ne!(host.engine().navigation_epoch(), epoch);
    host.settle();
    check_reset(&mut host);
}

#[test]
fn reset_by_second_reply_retires_the_mutation_queued_by_the_first() {
    let (_world, mut host) = signed_out();
    post(host.engine(), "pair", None);
    let epoch = host.engine().navigation_epoch();
    let seen = host.signal.count();
    host.origin.pump();
    host.wait_after(seen + 1);
    assert_eq!(host.origin.outstanding(), 2);
    host.origin.pump();
    assert_ne!(host.engine().navigation_epoch(), epoch);
    host.settle();
    check_retired(&mut host);
}

#[test]
fn two_actions_before_one_pump_keep_their_own_epochs() {
    let (_world, mut host) = signed_out();
    post(host.engine(), "issue", None);
    post(host.engine(), "reset", None);
    host.settle();
    check_reset(&mut host);

    // A mutation in the reset action itself belongs to the new realm.
    host.press("together");
    host.press("warm");
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(43.)));
    assert_eq!(
        host.engine().derive("outcome").and_then(Value::as_str),
        Some("")
    );
}

#[test]
fn reset_while_the_door_holds_replies() {
    let (world, mut host) = signed_out();
    queue_replies(&mut host, "issue");
    let (release, _, holder) = held_elsewhere(&world);
    host.origin.pump();
    assert_eq!(host.engine().slot("received"), Some(&Value::Number(0.)));
    post(host.engine(), "reset", None);
    release.send(()).unwrap();
    holder.join().unwrap();
    host.settle();
    check_reset(&mut host);
}

fn check_reset(host: &mut Host) {
    let engine = host.engine();
    assert_eq!(engine.slot("received"), Some(&Value::Number(7.)));
    check_retired(host);
}

fn check_retired(host: &mut Host) {
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
    let outcome = host.engine().derive("outcome").and_then(Value::as_str);
    assert!(
        outcome.is_some_and(|s| s.contains("change: [js:retired]")),
        "{outcome:?}"
    );
}

const FOLLOW: &str = r#"
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
let advance: (() => void) | undefined
let stopped = 0
let ticks = 0
export function visit(draft: string) {
  if (draft === "start") {
    setTimeout(() => { ticks++ }, 0)
    return 0
  }
  if (draft === "delay") return new Promise<number>(resolve => setTimeout(() => resolve(ticks), 0))
  if (draft !== "follow") return stopped
  return follow()
}
function follow(): AsyncIterator<number> {
  let sequence = 0
  let tick: (() => void) | undefined
  const timer = setInterval(() => {
    tick?.()
    tick = undefined
  }, 10)
  return {
    async next() {
      if (sequence) await new Promise<void>(resolve => { advance = resolve })
      await new Promise<void>(resolve => { tick = resolve })
      return { done: false as const, value: ++sequence }
    },
    async return() {
      clearInterval(timer)
      stopped++
      return { done: true as const, value: undefined }
    }
  }
}
export async function change(): Promise<number> {
  const response = await fetch("http://127.0.0.1:PORT/api/me", {})
  if (response.status === 200) advance?.()
  return response.status
}
"#;

fn wait_value(host: &mut Host, expected: f64) {
    pump_until(host, &format!("visits = {expected}"), |host| {
        host.present();
        assert_eq!(
            host.engine().derive("refused").and_then(Value::as_str),
            Some("")
        );
        host.engine().resource("visits") == Some(&Value::Number(expected))
    });
}

#[test]
fn timer_updates_follow_one_login_through_a_refresh() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(target, FOLLOW);
        host.sign_in(ACCOUNTS[0]);
        host.type_draft("start");
        host.type_draft("delay");
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
        host.type_draft("clear");
        post(host.engine(), "draft", Some("follow"));
        wait_value(&mut host, 1.);
        world.provider().expire_access();
        post(host.engine(), "write", None);
        wait_value(&mut host, 2.);
        assert_eq!(world.provider().refreshes(), 1);

        // Let the worker queue the next update, then retire the login before pumping it.
        host.carrier.hold.store(true, SeqCst);
        post(host.engine(), "write", None);
        wait_held(&mut host, 1);
        let (_, done) = host.carrier.held.lock().unwrap().pop().unwrap();
        host.carrier.release();
        done(response(vec![], vec![]));
        let seen = host.signal.count();
        host.origin.pump();
        host.wait_after(seen + 1);
        post(host.engine(), "sign-out", None);
        host.settle();
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(0.)));
        host.sign_in(ACCOUNTS[1]);
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(0.)));
    }
}

#[test]
fn an_iterator_waits_for_the_lease_and_closes_when_replaced() {
    let (world, mut host) = client("ios", FOLLOW);
    host.sign_in(ACCOUNTS[0]);
    post(host.engine(), "draft", Some("follow"));
    let seen = host.signal.count();
    host.origin.pump();
    host.wait_after(seen);
    let (release, _, holder) = held_elsewhere(&world);
    host.origin.pump();
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(0.)));
    release.send(()).unwrap();
    holder.join().unwrap();
    wait_value(&mut host, 1.);
    host.type_draft("leave");
    host.type_draft("check");
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
}

#[test]
fn account_actor_fetch_uses_the_login_without_exposing_it() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(
            target,
            r#"
import { fetch } from "exact:http"
export const grants = `net.fetch http://127.0.0.1:PORT
net.fetch http://127.0.0.1:8081`
export function change(): number { return 42 }
let count = 0
export async function visit(draft: string): Promise<number> {
  if (!draft) return 0
  if (draft === "other") return (await fetch("http://127.0.0.1:8081/", {})).status
  const url = draft === "denied" ? "http://127.0.0.1:9" : "http://127.0.0.1:PORT/api/me"
  if (draft === "manual") return (await fetch(url, {headers: { Authorization: "manual" }})).status
  const first = fetch(url, {})
  if (draft === "second" && (await fetch(url, {})).status !== 200) return -1
  const response = await first
  if (response.status !== 200 || !JSON.parse(new TextDecoder().decode(response.body)).subject) return -1
  return ++count
}
"#,
        );
        host.sign_in(ACCOUNTS[0]);
        let sent = host.carrier.handed();
        host.type_draft("denied");
        assert_eq!(host.carrier.handed(), sent);
        let error = host
            .engine()
            .derive("refused")
            .and_then(Value::as_str)
            .unwrap();
        assert!(error.contains("capability denied"), "{error}");
        host.type_draft("manual");
        assert_eq!(host.carrier.handed(), sent);
        assert!(!host
            .engine()
            .derive("refused")
            .and_then(Value::as_str)
            .unwrap()
            .is_empty());
        host.type_draft("first");
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
        world.provider().expire_access();
        hold_requests(&mut host, "second", 2);
        host.carrier.release();
        host.settle();
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(2.)));
        assert_eq!(world.provider().refreshes(), 1);
        let sent = host.carrier.bearers();
        assert_eq!(sent.len(), 6);
        assert!(sent[..4].iter().all(|s| s == &sent[0]));
        assert!(sent[4] != sent[0] && sent[5] == sent[4]);

        let (other, done) = hold(&mut host, "other");
        assert!(other
            .headers
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("authorization")));
        done(response(Vec::new(), Vec::new()));
        host.settle();
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(200.)));

        for draft in ["body", "header"] {
            let (_, done) = hold(&mut host, draft);
            let token = sent.last().unwrap();
            done(if draft == "body" {
                response(
                    Vec::new(),
                    format!(r#"{{"subject":"{token}"}}"#).into_bytes(),
                )
            } else {
                response(
                    vec![("X-Echo".into(), token.clone())],
                    br#"{"subject":"echo"}"#.to_vec(),
                )
            });
            host.settle();
            let error = host
                .engine()
                .derive("refused")
                .and_then(Value::as_str)
                .unwrap();
            assert!(!error.is_empty() && !error.contains(token));
            assert!(
                error.contains("the server's answer could not be read"),
                "{error}"
            );
        }

        let (request, done) = hold(&mut host, "late");
        let stale = host.origin.stale();
        post(host.engine(), "sign-out", None);
        host.origin.pump();
        assert!(host.carrier.cancels().contains(&request.id));
        done(response(Vec::new(), br#"{"subject":"old"}"#.to_vec()));
        host.settle();
        assert!(host.origin.stale() > stale);
        host.sign_in(ACCOUNTS[1]);
        host.type_draft("new login");
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
    }
}

fn response(headers: Vec<(String, String)>, body: Vec<u8>) -> exact_apple_account_origin::Answer {
    exact_apple_account_origin::Answer::Response {
        status: 200,
        headers,
        body,
    }
}

fn hold(host: &mut Host, draft: &str) -> (Request, exact_apple_account_origin::SendDone) {
    hold_requests(host, draft, 1);
    let held = host.carrier.held.lock().unwrap().pop().unwrap();
    host.carrier.release();
    held
}

fn hold_requests(host: &mut Host, draft: &str, count: usize) {
    host.carrier.hold.store(true, SeqCst);
    post(host.engine(), "draft", Some(draft));
    wait_held(host, count);
}

fn wait_held(host: &mut Host, count: usize) {
    pump_until(host, &format!("{count} held requests"), |host| {
        host.carrier.held() == count
    });
}

fn pump_until(host: &mut Host, goal: &str, ready: impl Fn(&mut Host) -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let seen = host.signal.count();
        host.origin.pump();
        if ready(host) {
            return;
        }
        assert!(
            Instant::now() < until,
            "waiting for {goal}, held {}, visits {:?}, resource failure {:?}, mutation failure {:?}",
            host.carrier.held(),
            host.engine().resource("visits").cloned(),
            host.engine().derive("refused").cloned(),
            host.engine().derive("outcome").cloned(),
        );
        host.signal.after(
            seen,
            host.origin.deadline().map_or(until, |at| at.min(until)),
        );
    }
}

const SHARED: &str = r#"
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
const url = "http://127.0.0.1:PORT/api/me"
let shared: Promise<number> | undefined
let count = 0
async function status() {
  const response = await fetch(url, {})
  if (response.status === 401 && (response.body.byteLength || response.headers["www-authenticate"])) return -1
  return response.status
}
export async function visit(draft: string): Promise<number> {
  if (draft === "shared") {
    shared = status()
    return await shared
  }
  return count
}
export async function change(): Promise<number> {
  if (shared) count += await shared
  count += await status()
  return count
}
"#;

#[test]
fn a_second_actor_source_can_fetch_after_awaiting_the_first() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(target, SHARED);
        host.sign_in(ACCOUNTS[0]);
        for superseded in [false, true] {
            hold_requests(&mut host, "shared", 1);
            post(host.engine(), "write", None);
            host.origin.pump();
            if superseded {
                // Replacing the resource must leave the mutation's shared promise alive.
                post(host.engine(), "draft", Some("new"));
                host.origin.pump();
                world.provider().expire_access();
            }
            host.carrier.release();
            host.settle();
            if !superseded {
                assert_eq!(host.engine().resource("visits"), Some(&Value::Number(200.)));
            }
            host.type_draft("read");
            let sum = if superseded { 800. } else { 400. };
            assert_eq!(host.engine().resource("visits"), Some(&Value::Number(sum)));
        }
        assert_eq!(world.provider().refreshes(), 1);
    }
}

#[test]
fn an_echoed_bearer_preserves_only_the_401_status_across_one_retry() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(target, SHARED);
        host.sign_in(ACCOUNTS[0]);
        hold_requests(&mut host, "shared", 1);
        for attempt in 0..2 {
            if attempt == 1 {
                wait_held(&mut host, 1);
            }
            let (request, done) = host.carrier.held.lock().unwrap().pop().unwrap();
            let bearer = request
                .headers
                .into_iter()
                .find(|(name, _)| name == "Authorization")
                .unwrap()
                .1;
            let token = bearer.strip_prefix("Bearer ").unwrap().as_bytes().to_vec();
            done(exact_apple_account_origin::Answer::Response {
                status: 401,
                headers: vec![("WWW-Authenticate".into(), bearer)],
                body: token,
            });
        }
        host.carrier.release();
        host.settle();
        assert_eq!(world.provider().refreshes(), 1);
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(401.)));
    }
}

#[test]
fn reset_cancels_a_pending_actor_mutation() {
    for target in ["ios", "macos"] {
        let (_world, mut host) = client(target, SHARED);
        host.sign_in(ACCOUNTS[0]);
        host.carrier.hold.store(true, SeqCst);
        post(host.engine(), "write", None);
        wait_held(&mut host, 1);
        let id = host.carrier.held_ids()[0];
        host.press("reset");
        assert!(host.carrier.cancels().contains(&id));
        assert_eq!(
            host.engine().derive("outcome").and_then(Value::as_str),
            Some("change: [js:retired]")
        );
    }
}

#[test]
fn a_memory_fault_in_a_read_cancels_an_open_write() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(
            target,
            r#"
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
let count = 0
export function visit(draft: string): number {
  if (draft === "overflow") return new ArrayBuffer(128 << 20).byteLength
  return ++count
}
export async function change(): Promise<number> {
  return (await fetch("http://127.0.0.1:PORT/api/me", { method: "POST" })).status
}
"#,
        );
        host.sign_in(ACCOUNTS[0]);
        let sent = host.carrier.sends();
        host.carrier.hold_tokens.store(true, SeqCst);
        post(host.engine(), "write", None);
        wait_held(&mut host, 1);
        let id = {
            let held = host.carrier.held.lock().unwrap();
            let request = &held[0].0;
            assert_eq!(request.method, "POST");
            assert!(request
                .headers
                .iter()
                .any(|(key, value)| key == "Authorization" && value.starts_with("Bearer ")));
            request.id
        };
        host.type_draft("overflow");
        let fault = host.engine().derive("refused").and_then(Value::as_str);
        assert!(fault.is_some_and(|s| s.contains("[js:oom]")), "{fault:?}");
        assert!(
            host.carrier.cancels().contains(&id),
            "write {id} still open"
        );
        host.carrier.release();
        host.type_draft("again");
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
        assert_eq!(host.carrier.sends(), sent);
        assert_eq!(world.provider().refreshes(), 0);
    }
}

#[test]
fn issuer_fragments_are_local_on_direct_and_redirected_hops() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(target, &SHARED.replace("/api/me", "/api/me?q=%23#profile"));
        host.sign_in(ACCOUNTS[0]);
        hold_requests(&mut host, "shared", 1);
        let (first, redirect) = host.carrier.held.lock().unwrap().pop().unwrap();
        redirect(exact_apple_account_origin::Answer::Response {
            status: 307,
            headers: vec![("Location".into(), "/api/next#section".into())],
            body: vec![],
        });
        wait_held(&mut host, 1);
        let (next, done) = host.carrier.held.lock().unwrap().pop().unwrap();
        done(response(vec![], vec![]));
        host.carrier.release();
        host.settle();
        let origin = format!("http://127.0.0.1:{}", world.port);
        let hops = [first, next].map(|request| {
            (
                request.url,
                request
                    .headers
                    .iter()
                    .any(|(key, _)| key == "Authorization"),
            )
        });
        assert_eq!(
            hops,
            [
                (format!("{origin}/api/me?q=%23"), true),
                (format!("{origin}/api/next"), true)
            ]
        );
        assert_eq!(host.engine().resource("visits"), Some(&Value::Number(200.)));
    }
}

const CHAT_READER: &str = r#"
import { fetch } from "exact:fetch"
import { fetch as request } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
export async function change(): Promise<number> {
  const response = await request("http://127.0.0.1:PORT/api/me", {})
  return response.status
}
export function visit(draft: string) {
  return draft === "follow" || draft === "lazy" ? follow(draft) : 0
}
function follow(draft: string): AsyncIterator<number> {
  const open = () => fetch("http://127.0.0.1:PORT/chat", {}).then(reply => reply.body.getReader())
  let ended = false
  let pending = draft === "lazy" ? undefined : open()
  let count = 0
  return {
    async next() {
      if (!pending) pending = open()
      const reader = await pending.catch(error => {
        if (!ended) throw error
        return undefined
      })
      if (!reader) return { done: true as const, value: undefined }
      const part = await reader.read()
      if (part.done) return { done: true as const, value: undefined }
      count += part.value.length
      return { done: false as const, value: count }
    },
    async return() {
      ended = true
      if (pending) {
        const reader = await pending.catch(() => undefined)
        if (reader) await reader.cancel()
      }
      return { done: true as const, value: undefined }
    }
  }
}
"#;

#[test]
fn account_reader_updates_before_eof_and_stops_with_its_resource_or_login() {
    for target in ["ios", "macos"] {
        let (_world, mut host) = client(target, CHAT_READER);
        host.sign_in(ACCOUNTS[0]);
        for leave in [true, false] {
            let (request, done) = hold(&mut host, "follow");
            assert!(request.headers.iter().any(|(k, _)| k == "Authorization"));
            let (parts, body) = std::sync::mpsc::sync_channel(4);
            let (closed, stopped) = std::sync::mpsc::channel::<()>();
            let (stream, task) = request.stream.unwrap();
            stream.send((body, Box::new((task, closed)))).unwrap();
            done(response(vec![], vec![]));
            for n in 1..=3 {
                parts.send(vec![b'x']).unwrap();
                wait_value(&mut host, n as f64);
            }
            if leave {
                post(host.engine(), "draft", Some("left"));
            } else {
                post(host.engine(), "sign-out", None);
            }
            host.settle();
            assert!(matches!(
                stopped.recv_timeout(Duration::from_secs(10)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ));
            assert!(host.carrier.cancels().contains(&request.id));
            // A pending read may still take the last bytes buffered by the delegate.
            let _ = parts.send(b"late".to_vec());
            drop(parts);
            host.settle();
            assert_eq!(host.engine().resource("visits"), Some(&Value::Number(0.)));
        }
        host.sign_in(ACCOUNTS[1]);
        for draft in ["follow", "lazy"] {
            hold_requests(&mut host, draft, 1);
            let id = host.carrier.held_ids()[0];
            post(host.engine(), "draft", Some("left"));
            pump_until(
                &mut host,
                &format!("cancel {draft} before headers"),
                |host| host.carrier.cancels().contains(&id),
            );
            host.carrier.release();
            host.settle();
        }
    }
}

#[path = "../../src/ffi/stream.rs"]
mod stream;
use exact_apple_account_origin::{Answer, SendDone};

#[test]
fn account_reader_retries_then_follows_a_redirect_and_rejects_a_split_echo() {
    for target in ["ios", "macos"] {
        let (world, mut host) = client(
            target,
            r#"
import { fetch } from "exact:fetch"
export const grants = "net.fetch http://127.0.0.1:PORT"
export function change(): number { return 0 }
export async function visit(draft: string) {
  if (draft !== "chat") return 0
  const reader = (await fetch("http://127.0.0.1:PORT/chat", {})).body.getReader()
  const first = await reader.read()
  if (first.done || first.value.length !== 1 || first.value[0] !== 65) return -1
  try {
    await reader.read()
    return -2
  } catch {
    return 1
  }
}
"#,
        );
        host.sign_in(ACCOUNTS[0]);
        hold_requests(&mut host, "chat", 1);
        let mut original = None;
        for status in [401, 307, 200] {
            wait_held(&mut host, 1);
            let (request, done) = host.carrier.held.lock().unwrap().pop().unwrap();
            let mut stream = stream::Stream::new(request.stream.unwrap(), &request.headers);
            let mut headers = vec![];
            match status {
                401 => original = stream.bearer.clone(),
                307 => {
                    assert_ne!(original, stream.bearer);
                    headers.push(("Location".into(), "/final".into()));
                }
                _ => assert!(request.url.ends_with("/final")),
            }
            assert_eq!(
                stream.head(
                    Answer::Response {
                        status,
                        headers,
                        body: vec![]
                    },
                    done
                ),
                status != 401
            );
            if status == 200 {
                let token = stream.bearer.clone().unwrap();
                let (start, end) = token.as_bytes().split_at(token.len() / 2);
                assert!(stream.write(&[b"A".as_slice(), start].concat()));
                assert!(!stream.write(end));
            }
            stream.finish();
        }
        host.carrier.release();
        wait_value(&mut host, 1.);
        assert_eq!(world.provider().refreshes(), 1);
    }
}

#[test]
fn account_readers_follow_their_window_and_login() {
    use exact_auth_door::Many;
    for target in ["ios", "macos"] {
        let (world, ibc) = compiled_client(target, CHAT_READER);
        let (mut origin, carrier, signal) = world.begins::<Many>(Some(ibc));
        let (a, b, c) = (3, 4, 5);
        origin.open_window(a, "/");
        origin.open_window(b, "/");
        macro_rules! engine {
            ($id:expr) => {
                origin.engine_for(origin.mount_in($id)).unwrap()
            };
        }
        macro_rules! until {
            ($ready:expr) => {{
                let end = Instant::now() + Duration::from_secs(10);
                loop {
                    let seen = signal.count();
                    origin.pump();
                    if origin.leaving() {
                        origin.views_gone();
                    }
                    for id in [a, b, c] {
                        if origin.mount_in(id) != 0 {
                            acknowledge(engine!(id));
                        }
                    }
                    if $ready {
                        break;
                    }
                    assert!(Instant::now() < end, "{}", stringify!($ready));
                    let soon = Instant::now() + Duration::from_millis(5);
                    signal.after(seen, origin.deadline().unwrap_or(soon).min(soon));
                }
            }};
        }
        until!(origin.mount_in(a) != 0 && origin.mount_in(b) != 0);
        carrier.pick(ACCOUNTS[0]);
        post(engine!(a), "sign-in", None);
        until!(
            origin.mount_in(a) != 0
                && origin.mount_in(b) != 0
                && account(engine!(b)).0 == "signed-in"
                && origin.outstanding() == 0
                && origin.settled()
        );
        carrier.hold.store(true, SeqCst);
        macro_rules! follow {
            ($id:expr,$draft:expr) => {{
                post(engine!($id), "draft", Some($draft));
                until!(carrier.held() == 1);
                let (request, done) = carrier.held.lock().unwrap().pop().unwrap();
                let (parts, body) = mpsc::sync_channel(4);
                let (stream, task) = request.stream.unwrap();
                stream.send((body, task)).unwrap();
                done(response(vec![], vec![]));
                (parts, request.id)
            }};
        }
        macro_rules! shows {
            ($id:expr,$n:expr) => {
                engine!($id).resource("visits") == Some(&Value::Number($n))
            };
        }
        let (first, id) = follow!(a, "follow");
        let (other, peer) = follow!(b, "follow");
        first.send(vec![1]).unwrap();
        other.send(vec![2, 3]).unwrap();
        until!(shows!(a, 1.) && shows!(b, 2.));

        world.provider().expire_access();
        post(engine!(a), "write", None);
        post(engine!(b), "write", None);
        until!(carrier.held() == 2);
        carrier.release();
        until!([a, b]
            .into_iter()
            .all(|id| engine!(id).derive("status") == Some(&Value::Number(200.))));
        assert_eq!(world.provider().refreshes(), 1);
        first.send(vec![7]).unwrap();
        other.send(vec![8]).unwrap();
        until!(shows!(a, 2.) && shows!(b, 3.));

        post(engine!(a), "restart", None);
        until!(carrier.cancels().contains(&id) && shows!(a, 0.));
        carrier.hold.store(true, SeqCst);
        let (next, second) = follow!(a, "lazy");
        next.send(vec![4]).unwrap();
        until!(shows!(a, 1.));
        origin.close_window(a);
        until!(carrier.cancels().contains(&second));
        other.send(vec![5]).unwrap();
        until!(shows!(b, 4.));
        carrier.hold.store(false, SeqCst);
        origin.open_window(c, "/");
        until!(origin.mount_in(c) != 0 && origin.outstanding() == 0 && origin.settled());
        carrier.hold.store(true, SeqCst);
        let (last, third) = follow!(c, "follow");
        last.send(vec![6]).unwrap();
        until!(shows!(c, 1.));
        post(engine!(b), "sign-out", None);
        until!(
            carrier.cancels().contains(&peer)
                && carrier.cancels().contains(&third)
                && origin.mount_in(b) != 0
                && origin.mount_in(c) != 0
                && account(engine!(b)).0 == "signed-out"
                && account(engine!(c)).0 == "signed-out"
        );
        carrier.hold.store(false, SeqCst);
        carrier.pick(ACCOUNTS[1]);
        post(engine!(c), "sign-in", None);
        until!(
            origin.mount_in(b) != 0
                && origin.mount_in(c) != 0
                && account(engine!(b)).0 == "signed-in"
                && origin.outstanding() == 0
                && origin.settled()
        );
        // Either delegate can still have buffered bytes from the previous login.
        let _ = other.send(vec![9]);
        let _ = last.send(vec![10]);
        drop((other, last));
        carrier.hold.store(true, SeqCst);
        let (fresh, _) = follow!(b, "follow");
        fresh.send(vec![1, 2, 3]).unwrap();
        until!(shows!(b, 3.));
        assert!(shows!(c, 0.));
    }
}

#[test]
fn actor_deadline_cancels_a_buffered_account_request() {
    let (_world, mut host) = client(
        "macos",
        r#"
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
export function change(): number { return 42 }
export async function visit(draft: string): Promise<number> {
  if (!draft) return 0
  try {
    return (await fetch("http://127.0.0.1:PORT/api/me", {exactTimeout: 500})).status
  } catch (e) { return (e as {kind:string}).kind === "Timeout" ? 1 : 2 }
}
"#,
    );
    host.sign_in(ACCOUNTS[0]);
    let (request, done) = hold(&mut host, "timeout");
    wait_value(&mut host, 1.);
    assert!(host.carrier.cancels().contains(&request.id));
    done(response(Vec::new(), Vec::new()));
    host.settle();
    assert_eq!(host.engine().resource("visits"), Some(&Value::Number(1.)));
}

#[test]
fn actor_deadline_frees_a_slot_while_the_call_waits_for_another_reply() {
    let (_world, mut host) = client(
        "macos",
        r#"
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:PORT"
const url = "http://127.0.0.1:PORT/api/me"
export async function visit(draft: string): Promise<number> {
  if (!draft) return 0
  const other = fetch(url, {})
  try {
    await fetch(url + "?timed", {exactTimeout: 500})
    return 2
  } catch (e) {
    if ((e as {kind:string}).kind !== "Timeout") return 3
    return (await other).status
  }
}
export async function change(): Promise<number> {
  const pending = []
  while (pending.length < 7) {
    try { pending.push(fetch(url, {})) }
    catch { await new Promise<void>(resolve => setTimeout(resolve, 1)) }
  }
  return (await pending[6]).status
}
"#,
    );
    host.sign_in(ACCOUNTS[0]);
    hold_requests(&mut host, "timeout", 2);
    let timed = host
        .carrier
        .held
        .lock()
        .unwrap()
        .iter()
        .find(|(request, _)| request.url.ends_with("?timed"))
        .unwrap()
        .0
        .id;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let seen = host.signal.count();
        host.origin.pump();
        if host.carrier.cancels().contains(&timed) {
            break;
        }
        host.signal.after(seen, until);
        assert!(
            host.signal.count() > seen,
            "deadline did not wake the account host"
        );
    }
    assert_eq!(host.carrier.held(), 1);
    post(host.engine(), "write", None);
    wait_held(&mut host, 8);
    host.carrier.release();
    wait_value(&mut host, 200.);
    host.settle();
}
