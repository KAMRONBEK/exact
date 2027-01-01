//! `app.ts` in the window of a local collection.
use super::timer_tests::{mounted_with_wakes, open};
use super::*;
use exact_plan::Value;
use std::{sync::mpsc, time::Duration};

const APP: &str = r#"use record from "local/recorder"
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource name = heading("general") as shape string else empty()
  mutation clip as shape string
  action add:
    send clip = record(title=name)
  view:
    column:
      button "Add" press=add testId="add"
      text name
      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

const CODE: &str = r#"
let finish;
function record(title) {
  __exact_turn_host("local/recorder#record", JSON.stringify({ title }));
  return new Promise(resolve => { finish = resolve; });
}
export function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "");
  if (!reply) return false;
  finish(JSON.parse(reply.slice(reply.indexOf(":+") + 2)));
  return true;
}
export async function heading(room) { return "room-" + await record(room); }
"#;

unsafe extern "C" fn notify(context: *mut c_void, _: bool) {
    let _ = (*context.cast::<mpsc::Sender<()>>()).send(());
}

unsafe extern "C" fn release(context: *mut c_void) {
    drop(Box::from_raw(context.cast::<mpsc::Sender<()>>()));
}

unsafe extern "C" fn receive(
    calls: *mut c_void,
    ticket: u64,
    _: u64,
    _: u64,
    _: u64,
    _: bool,
    _: u32,
    _: u32,
    _: *const u8,
    _: usize,
    args: *const u8,
    len: usize,
) {
    let args = std::str::from_utf8(slice::from_raw_parts(args, len)).unwrap();
    (*calls.cast::<Vec<(u64, String)>>()).push((ticket, args.into()));
}

extern "C" fn now() -> f64 {
    0.
}

unsafe extern "C" fn cancel(_: *mut c_void, _: u64) {}

fn collection(source: &str) -> contract::CompiledCollection {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("app.contract", source);
    write(
        "app.json",
        r#"{"app":{"id":"org.example.rooms","name":"Rooms"},"packages":["local/recorder"]}"#,
    );
    write(
        "modules/recorder/module.contract",
        "module:\n  async record(title: string) -> string\n",
    );
    write(
        "modules/recorder/macos/Recorder.swift",
        "final class RecorderModule: ExactModule {}\n",
    );
    let contract::PortCompiled::Collection(app) =
        contract::compile_path_ported_for_target(&dir.path().join("app.contract"), "macos")
            .unwrap()
    else {
        panic!("expected a collection")
    };
    app
}

#[test]
fn a_collection_answers_typescript_that_awaits_a_swift_module() {
    let app = collection(APP);
    let code = exact_js_ibex_compile::compile_module("app.ts", CODE)
        .unwrap()
        .bytes;
    let (raw, _directory, store) = mounted_with_wakes(&app);
    let (wake, woken) = mpsc::channel::<()>();
    unsafe {
        // `MacCalls` passes no plan bytes for a collection, so the window has to supply its plan.
        let worker = exact_origin_calls_start(
            raw,
            ptr::null(),
            0,
            code.as_ptr(),
            code.len(),
            ptr::null(),
            Box::into_raw(Box::new(wake)).cast(),
            notify,
            release,
        );
        assert!(!worker.is_null());
        assert!(exact_origin_view_live_clock(raw, now));
        open(raw, false);
        while (&*raw.cast::<Presentation>())
            .started
            .engine
            .0
            .collection_opening()
        {
            store.recv_timeout(Duration::from_secs(10)).unwrap();
            (*raw.cast::<Presentation>()).pump();
        }
        let mut calls = Vec::<(u64, String)>::new();
        let mut answered = false;
        loop {
            // `pumpMacCalls` makes two rounds, since the first pump only collects the nested call.
            for _ in 0..2 {
                modules::exact_origin_modules_take(
                    raw,
                    ptr::from_mut(&mut calls).cast(),
                    false,
                    receive,
                    cancel,
                );
                assert!(exact_origin_app_calls_pump(worker, raw));
            }
            if let (false, Some((ticket, args))) = (answered, calls.first()) {
                assert!(args.contains("general"), "{args}");
                let reply = b"\"recorded\"";
                modules::exact_origin_modules_reply(
                    raw,
                    *ticket,
                    true,
                    reply.as_ptr(),
                    reply.len(),
                );
                answered = true;
            }
            let name = (&*raw.cast::<Presentation>())
                .started
                .engine
                .0
                .resource("name")
                .cloned();
            if name == Some(Value::str("room-recorded")) {
                break;
            }
            woken
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("name is {name:?} after {calls:?}"));
        }
        exact_apple_session::mac_calls::exact_mac_calls_close(worker);
        exact_origin_view_free(raw);
    }
}

#[test]
fn cancelled_answer_cannot_consume_the_next_handlers_write() {
    use exact_engine_api::{Answered, Engine, Event, Question, Verdict};
    let app = collection(
        &APP.replace(
            "resource name = heading(\"general\") as shape string else empty()",
            r#"state name = "room"
  mutation old as shape string
  mutation saved as shape string then save
  action sendBoth:
    send old = heading("old")
    send saved = heading("new")
  action stop:
    old = none
  action save:
    match saved:
      case some(title):
        write notes.add(Note(title=title))
      case none:
        name = "failed""#,
        )
        .replace(
            "      text name",
            r#"      text name
      button "Send" press=sendBoth testId="send"
      button "Stop" press=stop testId="stop""#,
        ),
    );
    let code = exact_js_ibex_compile::compile_module(
        "app.ts",
        "export function heading(room) { return room; }",
    )
    .unwrap()
    .bytes;
    let (raw, _directory, store) = mounted_with_wakes(&app);
    let (wake, woken) = mpsc::channel::<()>();
    unsafe {
        let worker = exact_origin_calls_start(
            raw,
            ptr::null(),
            0,
            code.as_ptr(),
            code.len(),
            ptr::null(),
            Box::into_raw(Box::new(wake)).cast(),
            notify,
            release,
        );
        assert!(!worker.is_null());
        assert!(exact_origin_view_live_clock(raw, now));
        open(raw, false);
        while (&*raw.cast::<Presentation>())
            .started
            .engine
            .0
            .collection_opening()
        {
            store.recv_timeout(Duration::from_secs(10)).unwrap();
            (*raw.cast::<Presentation>()).pump();
        }
        let press = |id: &str| {
            let e = &mut (&mut *raw.cast::<Presentation>()).started.engine.0;
            let Ok(Answered::Node(Some(node))) = e.sync(Question::Find { test_id: id.into() })
            else {
                panic!("{id}")
            };
            assert_eq!(e.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(e.run(), Verdict::Accepted);
        };
        press("send");
        let mut calls = Vec::<(u64, String)>::new();
        modules::exact_origin_modules_take(
            raw,
            ptr::from_mut(&mut calls).cast(),
            false,
            receive,
            cancel,
        );
        assert!(exact_origin_app_calls_pump(worker, raw));
        woken.recv_timeout(Duration::from_secs(10)).unwrap();
        press("stop");
        assert!(exact_origin_app_calls_pump(worker, raw));
        let unsaved = (&*raw.cast::<Presentation>()).started.engine.0.unsaved();
        exact_apple_session::mac_calls::exact_mac_calls_close(worker);
        exact_origin_view_free(raw);
        assert_eq!(unsaved, 1);
    }
}
