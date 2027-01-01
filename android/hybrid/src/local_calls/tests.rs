use super::*;
use crate::FixedMeasure;
use exact_engine_api::{SafeAreaInsets, Viewport};
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_plan::Value;
use exact_scene::Text;

// Keep the module declarations on the plan. Only the script opens the stream.
const PLAN: &str = r#"use samples, read from "local/counter"
component App:
  state live = true
  resource raw = samples() when false as shape string else empty()
  resource item = collect() when live as shape string else empty()
  resource echo = copyText(item) as shape string
  mutation saved as shape string
  action stop:
    live = false
  action ask:
    send saved = read(label="own")
  action start:
    send saved = collect()
  view:
    column:
      text `Echo: ${echo}`
      text `Saved: ${saved ?? ""}`
      button "Press" press=stop
"#;

const MODULE: &str = r#"
let done, fail;
function answer() {
  return new Promise((resolve, reject) => { done = resolve; fail = reject; });
}
function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "");
  if (!reply) return false;
  if (reply[2] === "+") done(JSON.parse(reply.slice(3)));
  else fail(Error(reply));
  return true;
}
async function* samples() {
  const id = __exact_turn_host("@stream local/counter#samples", "{}");
  try { yield (await answer())[0]; }
  finally { __exact_turn_host("@close", id); }
}
function copyText(text) { return text; }
export { collect, copyText, __exactLocalPump };"#;

fn boot(collect: &str, worker: bool) -> Session {
    let contract = if worker {
        PLAN.replace("press=stop", "press=start")
            .replace("live = true", "live = false")
    } else {
        PLAN.to_owned()
    };
    boot_page(&contract, collect, worker)
}

fn boot_page(contract: &str, collect: &str, worker: bool) -> Session {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let plan = contract::compile_path_source(&path, contract).unwrap();
    let import = if worker {
        "import { fetch } from \"exact:http\";"
    } else {
        ""
    };
    let source = format!("{import}\n{collect}\n{MODULE}");
    let range = source.rfind("export {").unwrap()..source.len();
    let bindings =
        ["collect", "copyText", "__exactLocalPump"].map(|name| (name.into(), name.into()));
    let input = BundleInput::admit(&source, range.clone(), &bindings).unwrap();
    let input = if worker { input.with_http() } else { input };
    let mut code = compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    if worker {
        code = code.with_fetch_grants(&["net.fetch https://127.0.0.1:4433".into()]);
    }
    let mut session = Session::boot_with_kept_and_ibc(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        None,
        Some(code.bytes),
    )
    .unwrap();
    #[cfg(exact_app_library)]
    session.install_no_app_libraries(0);
    session.take_and_acknowledge_delta().unwrap();
    session
}

fn press(session: &mut Session) {
    let scene = session.snapshot();
    let button = scene
        .all_reading_order()
        .into_iter()
        .find(|&id| scene.item(id).unwrap().node.kind == exact_scene::Kind::Button as u32)
        .unwrap();
    assert!(session.press(
        scene.header.revision,
        button,
        scene.item(button).unwrap().node.generation,
        2
    ));
}

fn shown(session: &Session, expected: &str) {
    let scene = session.snapshot();
    let texts: Vec<_> = scene
        .all_reading_order()
        .into_iter()
        .filter_map(|id| scene.row::<Text>(id).map(|(_, text)| text.as_str()))
        .collect();
    assert!(texts.contains(&expected), "{texts:?}");
}

fn reader(session: &mut Session) -> u64 {
    let bytes = session.take_local_calls();
    assert!(bytes.len() >= 20, "the script did not open a reader");
    assert_eq!(
        bytes.len(),
        4 + u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
    );
    assert_eq!(&bytes[12..20], &u64::MAX.to_le_bytes());
    u64::from_le_bytes(bytes[4..12].try_into().unwrap())
}

fn revoked(id: u64) -> Vec<u8> {
    [8u32.to_le_bytes().as_slice(), &(-(id as i64)).to_le_bytes()].concat()
}

fn publish(session: &mut Session, id: u64) {
    assert_eq!(
        session.publish_local_sample(id, 1, &Value::from("first").to_bytes(), 1),
        Some(Verdict::Accepted)
    );
}

#[test]
fn late_sample_and_completion_cannot_answer_the_outer_call() {
    let mut session = boot(
        r#"async function collect() {
            for await (const value of samples()) break;
            __exact_turn_host("local/counter#read", '{"label":"own"}');
            return await answer();
        }"#,
        false,
    );
    let id = reader(&mut session);
    publish(&mut session, id);
    let late = Value::from("late").to_bytes();
    let sample = session.publish_local_sample(id, 2, &late, 2);
    let ended = session.complete_local_call(id, Some(late), 2);
    assert_eq!((sample, ended), (None, false));
    let requests = session.take_local_calls();
    let request = requests.strip_prefix(revoked(id).as_slice()).unwrap();
    let ticket = u64::from_le_bytes(request[4..12].try_into().unwrap());
    assert!(session.complete_local_call(ticket, Some(Value::from("own").to_bytes()), 3));
    session.take_and_acknowledge_delta().unwrap();
    shown(&session, "Echo: own");
}

#[test]
fn late_sample_cannot_publish_for_the_generator_that_closed_the_stream() {
    let mut session = boot(
        r#"async function* collect() {
            for await (const value of samples()) {
                yield value;
                break;
            }
            __exact_turn_host("local/counter#read", '{"label":"own"}');
            yield await answer();
        }"#,
        false,
    );
    let id = reader(&mut session);
    publish(&mut session, id);
    session.take_and_acknowledge_delta().unwrap();
    let pull = session.take_local_calls();
    let ticket = u64::from_le_bytes(pull[4..].try_into().unwrap());
    assert!(session.complete_local_call(ticket, Some(vec![]), 2));
    assert_eq!(
        session.publish_local_sample(id, 2, &Value::from("late").to_bytes(), 3),
        None
    );
    assert!(session.take_and_acknowledge_delta().is_none());
}

#[test]
fn first_yield_reaches_a_dependent_resource_in_the_boot_turn() {
    let session = boot(
        r#"async function* collect() {
            yield "ready";
            for await (const value of samples()) yield value;
        }"#,
        false,
    );
    shown(&session, "Echo: ready");
}

const RETURN: &str = r#"async function collect() {
    for await (const value of samples()) return value;
}"#;

fn returned(session: &mut Session, id: u64, text: &str) {
    // The next drain would revoke even a reader whose close request went missing.
    assert!(matches!(session.local_calls.active[&id].1, Kind::Retired));
    assert_eq!(session.take_local_calls(), revoked(id));
    assert!(session.take_local_calls().is_empty());
    session.take_and_acknowledge_delta().unwrap();
    shown(session, text);
}

#[test]
fn returning_from_a_loop_closes_the_reader_with_the_reply() {
    let mut session = boot(RETURN, false);
    let id = reader(&mut session);
    publish(&mut session, id);
    returned(&mut session, id, "Echo: first");
}

#[cfg(exact_app_http)]
#[test]
fn returning_from_a_worker_loop_closes_the_reader_with_the_reply() {
    use std::sync::{mpsc, Arc};
    let mut session = boot(RETURN, true);
    let (post, events) = mpsc::channel();
    session.install_app_http(
        Arc::new(|_, _, _| None),
        Arc::new(move || {
            let _ = post.send(());
        }),
    );
    let wake = |session: &mut Session| {
        events
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap();
        assert!(session.wake_app_http(3));
    };
    press(&mut session);
    wake(&mut session);
    let id = reader(&mut session);
    publish(&mut session, id);
    wake(&mut session);
    returned(&mut session, id, "Saved: first");
}

#[cfg(debug_assertions)]
#[test]
fn retiring_a_resource_at_a_yield_or_an_await_runs_finally_once() {
    for yielding in [false, true] {
        let mut session = boot(
            r#"async function* collect() {
                try { for await (const value of samples()) yield value; }
                finally { console.log("closed"); }
            }"#,
            false,
        );
        let id = reader(&mut session);
        let (_, script) = session.local_calls.scripts.values().next().unwrap();
        let console = script.observe_console().unwrap();
        let pull = if yielding {
            publish(&mut session, id);
            session.take_and_acknowledge_delta().unwrap();
            let pulls = session.take_local_calls();
            Some(u64::from_le_bytes(pulls[4..].try_into().unwrap()))
        } else {
            None
        };
        assert!(console().is_empty());
        press(&mut session);
        assert_eq!(session.take_local_calls(), revoked(id));
        assert!(!session.complete_local_call(id, None, 3));
        if let Some(ticket) = pull {
            assert!(!session.complete_local_call(ticket, Some(vec![]), 3));
        }
        assert!(session.take_local_calls().is_empty());
        assert_eq!(console(), ["[log] closed"]);
    }
}

#[test]
fn each_key_of_a_resource_keeps_its_own_reader() {
    let keyed = PLAN
        .replace("state live = true", "state keys = [\"a\", \"b\"]")
        .replace(
            "collect() when live as shape string else empty()",
            "collect(key) for key in keys key=key as shape string",
        )
        .replace("copyText(item)", "copyText(item.join(\" \"))")
        .replace("live = false", "keys = [\"b\"]")
        .replace("send saved = collect()", "send saved = copyText(\"\")");
    let mut session = boot_page(
        &keyed,
        "async function* collect(key) { for await (const value of samples()) yield key + value; }",
        false,
    );
    // The frames of both calls follow each other.
    let frames = |session: &mut Session| {
        let bytes = session.take_local_calls();
        let (mut rest, mut ids) = (bytes.as_slice(), Vec::new());
        while let Some((length, tail)) = rest.split_first_chunk() {
            let (frame, tail) = tail.split_at(u32::from_le_bytes(*length) as usize);
            ids.push(i64::from_le_bytes(frame[..8].try_into().unwrap()));
            rest = tail;
        }
        ids
    };
    let opened = frames(&mut session);
    let [a, b] = opened[..] else {
        panic!("{opened:?}")
    };
    let mut publish = |session: &mut Session, id: i64, value: &str| {
        let value = Value::from(value).to_bytes();
        session.publish_local_sample(id as u64, 1, &value, 1)
    };
    assert_eq!(publish(&mut session, b, "1"), Some(Verdict::Accepted));
    session.take_and_acknowledge_delta().unwrap();
    shown(&session, "Echo:  b1");
    assert_eq!(publish(&mut session, a, "2"), Some(Verdict::Accepted));
    session.take_and_acknowledge_delta().unwrap();
    shown(&session, "Echo: a2 b1");
    frames(&mut session);
    press(&mut session);
    session.take_and_acknowledge_delta().unwrap();
    shown(&session, "Echo: b1");
    assert_eq!(frames(&mut session), [-a]);
}
