//! Android app sources can use precompiled bytecode or a linked Rust worker.

#[cfg(exact_rust_sources)]
use exact_android::SourceSession;
use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

#[cfg(any(exact_rust_sources, all(exact_native, exact_local_calls)))]
mod wire;

fn viewport() -> Viewport {
    Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    }
}

#[cfg(exact_rust_sources)]
fn open_linked(plan: &[u8], rust_sources: &[&str]) -> Result<Session, String> {
    Session::boot_with_inputs(
        plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
        exact_android::BootInputs {
            rust_sources,
            ..Default::default()
        },
    )
}

#[test]
fn non_ibc_boot_and_stub_isolation_contracts_hold() {
    let plan = contract::compile("component App\n  view\n    text \"hello\"\n")
        .expect("compile plain contract")
        .encode();
    let mut session = Session::boot_with_kept_and_ibc(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
        None,
        None,
    )
    .expect("boot without ibc");
    assert!(session.take_and_acknowledge_delta().is_some());

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let stub =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/ExactIbexBootStub.kt"))
            .unwrap();
    let real =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/ibex/ExactIbexBoot.kt"))
            .unwrap();
    let native_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/Native.kt")).unwrap();
    let build_sh = std::fs::read_to_string(root.join("build.sh")).unwrap();

    assert!(
        !stub.contains("assets.open") && !stub.contains("IbexNative"),
        "non-IBC stub must carry zero asset open or IbexNative references (P9)"
    );
    assert!(
        !native_kt.contains("WithIbc"),
        "base Native.kt must carry zero IBC JNI methods (P9)"
    );
    assert!(
        real.contains("context.releaseFiles().open(\"app.ibc\")")
            && !real.contains("assets.open")
            && real.contains("IbexNative"),
        "real ExactIbexBoot must read app.ibc of the release that runs fail-closed and call IbexNative"
    );
    assert!(
        !real.contains("UnsatisfiedLinkError"),
        "ExactIbexBoot must fail closed instead of falling back on UnsatisfiedLinkError (P13)"
    );
    let sources = std::fs::read_to_string(root.join("host-sources.sh")).unwrap();
    assert!(sources.contains("ExactIbexBootStub.kt"));
    assert!(build_sh.contains("ibex/ExactIbexBoot.kt"));
    assert!(build_sh.contains("Java_exact_android_IbexNative_*"));
    assert!(build_sh.contains("ibex-carrier"));
    assert!(include_str!("../package-apk.sh").contains("-0 .ibc"));
}

#[cfg(not(feature = "ibex-carrier"))]
#[test]
fn without_ibex_reject_bytecode_and_require_exactly_the_linked_sources() {
    let plan = contract::compile("component App\n  view\n    text \"hello\"\n")
        .expect("compile plain contract")
        .encode();
    for bad_ibc in [vec![], b"IBC0".to_vec()] {
        let err = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(bad_ibc),
        )
        .err()
        .expect("any Some(ibc) must fail closed without ibex-carrier feature");
        assert!(err.contains("ibex-carrier"), "{err}");
    }
    let source = "type Out = { msg: string }\ncomponent App\n  resource r = greet(\"world\") as shape Out else empty()\n  view\n    text r.msg\n";
    let src_plan = contract::compile(source).unwrap().encode();
    let error = Session::boot(
        &src_plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .err()
    .expect("no carrier registered");
    #[cfg(not(exact_rust_sources))]
    assert!(error.contains("ibex-carrier"));
    #[cfg(exact_rust_sources)]
    {
        use exact_engine_api::Verdict;
        assert!(error.contains("sources differ"));
        let plain = exact_android::BootInputs {
            source_provider: Some((std::sync::Arc::new(|| {}), |_| {
                panic!("plain plans must not start a source provider")
            })),
            ..Default::default()
        };
        let mut plain = Session::boot_with_inputs(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            plain,
        )
        .unwrap();
        assert!(!plain.owner_wake(1));
        // A provider can leave a call queued until its worker has room for it.
        let (wake, wakes) = std::sync::mpsc::channel();
        let inputs = exact_android::BootInputs::default().with_linked_sources(
            (&["greet"], |wake| {
                Box::new(move |session, now| {
                    if now >= 5 && !session.take_source_calls(now).is_empty() {
                        wake();
                    }
                })
            }),
            std::sync::Arc::new(move || wake.send(()).unwrap()),
        );
        let mut deferred = Session::boot_with_inputs(
            &src_plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            inputs,
        )
        .unwrap();
        assert!(wakes.try_recv().is_err());
        assert!(!deferred.owner_wake(5), "taking a call requested a drain");
        assert!(wakes.try_recv().is_ok());
        let other = contract::compile(&source.replace("greet", "welcome"))
            .unwrap()
            .encode();
        for bad in [
            open_linked(&plan, &["greet"]),
            open_linked(&src_plan, &["welcome"]),
            open_linked(&other, &["greet"]),
            open_linked(&src_plan, &["greet", "welcome"]),
        ] {
            assert!(bad.err().unwrap().contains("sources differ"));
        }
        let first = open_linked(&src_plan, &["greet"]).unwrap();
        let second = open_linked(&other, &["welcome"]).unwrap();
        for (mut session, name, answer) in [
            (first, "greet", "hello"),
            (second, "welcome", "good morning"),
        ] {
            let calls = session.take_source_calls(10);
            let [call] = calls.as_slice() else {
                panic!("expected one call")
            };
            assert_eq!(call.source, name);
            let value = exact_plan::Value::record(vec![exact_plan::Value::str(answer)]);
            let complete = |session: &mut Session| {
                session.complete_source(&call.capability, Ok(value.to_bytes()), 10)
            };
            assert_eq!(complete(&mut session), Verdict::Accepted);
            assert_eq!(complete(&mut session), Verdict::Consumed);
            assert!(session.take_source_calls(10).is_empty());
            assert!(session.take_source_cancels().is_empty());
            let mut view = wire::Mirror::default();
            view.apply(session.take_delta().unwrap());
            let snapshot = session.snapshot();
            assert!(view.reachable().into_iter().any(|id| {
                let node = &view.nodes[&id];
                node.text == answer
                    && snapshot.item(id).unwrap().node.generation == node.generation
                    && snapshot
                        .row::<exact_scene::Text>(id)
                        .is_some_and(|(_, text)| text == answer)
            }));
            assert!(session.acknowledge_in_flight());
        }
    }
}

#[cfg(any(exact_rust_sources, feature = "ibex-carrier"))]
mod source_runtime_tests {
    use super::*;
    #[cfg(feature = "ibex-carrier")]
    use exact_android::window::AndroidApp;
    #[cfg(feature = "ibex-carrier")]
    use exact_js_ibex_compile::compile_module;
    use exact_scene::{Kind, Snapshot, Text};

    #[cfg(exact_rust_sources)]
    mod queries;

    const NOTES_CONTRACT: &str = r#"
type Summary = {
  title: string,
  words: number,
}

component NotesApp:
  state query = "roadmap"
  resource summary = summarizeNote(query) as shape Summary else empty()
  action switchQuery:
    query = query == "roadmap" ? "shipping notes ok" : "roadmap"
  view:
    column:
      button press=switchQuery testId="switch":
        text "Switch"
      text `Title: ${summary.title}`
      text `Words: ${summary.words}`
"#;

    #[cfg(feature = "ibex-carrier")]
    const NOTES_TS: &str = r#"
let turnLeak = 0;
export function summarizeNote(query: string): { title: string; words: number } {
  turnLeak += 1;
  const parts = query.trim().split(/\s+/).filter((w) => w.length > 0);
  return {
    title: `${query.toUpperCase()}#${turnLeak}`,
    words: parts.length,
  };
}
"#;

    fn scene_texts(snapshot: &Snapshot) -> Vec<String> {
        snapshot
            .all_reading_order()
            .into_iter()
            .filter_map(|id| snapshot.row::<Text>(id).map(|(_, text)| text.clone()))
            .collect()
    }

    fn button_id_and_gen(snapshot: &Snapshot) -> (u32, u32) {
        for id in snapshot.all_reading_order() {
            if let Some(item) = snapshot.item(id) {
                if item.node.kind == Kind::Button as u32 {
                    return (id, item.node.generation);
                }
            }
        }
        panic!("switch button not found");
    }

    #[cfg(feature = "ibex-carrier")]
    #[test]
    fn long_list_recipe_loads_all_three_pages_across_fresh_calls() {
        let recipe = include_str!("../../../contract/reference/docs/recipes/long-lists.md");
        let block = |fence| {
            recipe
                .split_once(fence)
                .unwrap()
                .1
                .split_once("```")
                .unwrap()
                .0
        };
        let plan = contract::compile(block("```contract\n")).unwrap().encode();
        let ibc = compile_module("app.ts", block("```ts\n")).unwrap();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            Viewport {
                height: 400.,
                ..viewport()
            },
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes),
        )
        .unwrap();
        session.take_and_acknowledge_delta().expect("first page");
        let snapshot = session.snapshot();
        let list = snapshot
            .all_reading_order()
            .into_iter()
            .find(|&id| snapshot.item(id).unwrap().node.flags & exact_scene::flag::SCROLLS != 0)
            .expect("products list");
        // Jump straight between page ends, with no intervening scroll to rearm reachend.
        let mut seen = std::collections::BTreeSet::from_iter(scene_texts(snapshot));
        for (now, offset) in [(1, 600.), (2, 1800.), (3, 3000.)] {
            assert!(session.scroll(list, offset, now));
            let _ = session.take_and_acknowledge_delta();
            seen.extend(scene_texts(session.snapshot()));
        }
        assert!(seen.remove("End of list"));
        assert_eq!(seen, (1..=60).map(|n| format!("Product {n}")).collect());
        assert!(session.scroll(list, 0., 4));
        let _ = session.take_and_acknowledge_delta();
        assert!(scene_texts(session.snapshot())
            .iter()
            .any(|s| s == "Product 1"));
    }

    #[cfg(feature = "ibex-carrier")]
    #[test]
    fn session_drives_precompiled_ibex_calls_on_boot_and_events_end_to_end() {
        let plan = contract::compile(NOTES_CONTRACT)
            .expect("compile notes contract")
            .encode();
        let ibc = compile_module("app.ts", NOTES_TS).expect("compile app.ts to .ibc");
        assert!(ibc.bytes.starts_with(b"IBC0"));

        let mut session = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes.clone()),
        )
        .expect("boot with valid app.ibc");
        assert!(session.take_and_acknowledge_delta().is_some());

        let texts1 = scene_texts(session.snapshot());
        assert!(
            texts1.iter().any(|t| t == "Title: ROADMAP#1"),
            "initial boot must drive ibex call and render Title: ROADMAP#1; got {texts1:?}"
        );
        assert!(
            texts1.iter().any(|t| t == "Words: 1"),
            "initial boot must render Words: 1; got {texts1:?}"
        );

        let (btn_id, btn_gen) = button_id_and_gen(session.snapshot());
        let rev = session.snapshot().header.revision;
        assert!(session.press(rev, btn_id, btn_gen, 16));
        assert!(session.take_and_acknowledge_delta().is_some());

        let texts2 = scene_texts(session.snapshot());
        assert!(
            texts2.iter().any(|t| t == "Title: SHIPPING NOTES OK#1"),
            "press must drive second ibex call with stateless isolation (#1); got {texts2:?}"
        );
        assert!(
            texts2.iter().any(|t| t == "Words: 3"),
            "press must update Words: 3; got {texts2:?}"
        );

        // Multi-window shared AndroidApp session must also drive app.ibc end-to-end.
        let app = AndroidApp::from_bytes(&plan).expect("open shared AndroidApp");
        let mut win = Session::new_in_app_with_kept_and_ibc(
            &app,
            2,
            true,
            false,
            "/",
            None,
            None,
            Some(ibc.bytes),
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        )
        .expect("boot multi-window session with valid app.ibc");
        assert!(win.take_and_acknowledge_delta().is_some());
        let win_texts = scene_texts(win.snapshot());
        assert!(
            win_texts.iter().any(|t| t == "Title: ROADMAP#1"),
            "multi-window boot must drive app.ibc; got {win_texts:?}"
        );
    }

    #[cfg(feature = "ibex-carrier")]
    #[test]
    fn corrupt_empty_or_missing_ibc_fails_closed_at_boot() {
        let plan = contract::compile("component App\n  view\n    text \"hello\"\n")
            .expect("compile plain contract")
            .encode();
        let err = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(b"NOT_A_VALID_IBC_PAYLOAD".to_vec()),
        )
        .err()
        .expect("corrupt app.ibc must fail closed");
        assert!(
            err.contains("open_ibex_carrier"),
            "expected open_ibex_carrier refusal, got: {err}"
        );

        let src_plan = contract::compile(NOTES_CONTRACT)
            .expect("compile notes contract")
            .encode();
        let err_none = Session::boot_with_kept_and_ibc(
            &src_plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            None,
        )
        .err()
        .expect("app-source plan with ibc=None must fail closed");
        assert!(err_none.contains("app.ibc"), "{err_none}");

        let err_empty = Session::boot_with_kept_and_ibc(
            &src_plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(Vec::new()),
        )
        .err()
        .expect("app-source plan with empty ibc must fail closed");
        assert!(err_empty.contains("empty app.ibc"), "{err_empty}");
    }

    #[cfg(exact_rust_sources)]
    exact_android::register_rust_sources!(["greet"], |wake: exact_android::SourceWake| {
        let (send, replies) = std::sync::mpsc::channel();
        move |session: &mut dyn SourceSession, now: u64| {
            for (cap, bytes) in replies.try_iter() {
                assert_eq!(
                    session.complete_source(&cap, Ok(bytes), now),
                    exact_engine_api::Verdict::Accepted
                );
            }
            for call in session.take_source_calls(now) {
                use exact_plan::Value;
                assert_eq!(call.source, "greet");
                assert_eq!(call.args, Value::list(vec![Value::str("alpha")]).to_bytes());
                let inline = Value::record(vec![Value::str("inline")]);
                assert_eq!(
                    session.complete_source(&call.capability, Ok(inline.to_bytes()), now),
                    exact_engine_api::Verdict::ReplyRefused
                );
                let (send, wake) = (send.clone(), wake.clone());
                std::thread::spawn(move || {
                    let value = Value::record(vec![Value::str("ALPHA")]);
                    if send.send((call.capability, value.to_bytes())).is_ok() {
                        wake();
                    }
                });
            }
        }
    });

    #[cfg(all(exact_local_calls, feature = "app-modules"))]
    #[cfg(exact_rust_sources)]
    #[test]
    fn a_local_call_reads_each_page_from_the_same_rust_worker() {
        use exact_engine_api::Reply;
        use exact_plan::Value;
        let app = tempfile::tempdir().unwrap();
        let root = app.path();
        std::fs::create_dir_all(root.join("modules/counter")).unwrap();
        std::fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"example.reader","name":"Reader"},"packages":["local/counter"]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("modules/counter/module.contract"),
            "module:\n  read caption(label: string) -> string\n",
        )
        .unwrap();
        let plan = contract::compile_path_source(
            &root.join("app.contract"),
            r#"use caption from "local/counter"
component App:
  state page = 1
  action next:
    page = page + 1
  resource article = articles(page) as shape string
  resource label = caption(label=article) when article != "" as shape string
  view:
    column:
      text label
      button "Next" press=next
"#,
        )
        .unwrap()
        .encode();
        for id in 1..=2 {
            let (notify, wakes) = std::sync::mpsc::channel();
            let inputs = exact_android::BootInputs::default().with_linked_sources(
                (&["articles"], |wake| {
                    Box::new(exact_android::query_worker(wake, |_| {
                        let mut count = 0;
                        move |source, args, _| {
                            count += 1;
                            assert_eq!(source, "articles");
                            assert_eq!(
                                args,
                                Value::list(vec![Value::Number(count as f64)]).to_bytes()
                            );
                            Reply::Called(Ok(Value::from(format!("read {count}")).to_bytes()))
                        }
                    }))
                }),
                std::sync::Arc::new(move || notify.send(std::thread::current().id()).unwrap()),
            );
            let mut session = Session::boot_with_inputs(
                &plan,
                id,
                viewport(),
                SafeAreaInsets::default(),
                FixedMeasure,
                inputs,
            )
            .unwrap();
            session.take_and_acknowledge_delta();
            for page in 1..=2 {
                if page == 2 {
                    let (button, generation) = button_id_and_gen(session.snapshot());
                    assert!(session.press(
                        session.snapshot().header.revision,
                        button,
                        generation,
                        3
                    ));
                }
                let worker = wakes
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
                assert_ne!(worker, std::thread::current().id());
                assert!(session.owner_wake(4));
                let value = Value::from(format!("read {page}"));
                let (ticket, _) = super::wire::local_call(
                    &session.take_local_calls(),
                    "local/counter",
                    "caption",
                    Value::list(vec![Value::record(vec![value.clone()])]),
                );
                assert!(session.complete_local_call(ticket, Some(value.to_bytes()), 5));
                session.take_and_acknowledge_delta();
                assert!(scene_texts(session.snapshot()).contains(&format!("read {page}")));
            }
        }
    }

    /// Android shows the children of a canvas whose drawer the app's crate exports.
    #[cfg(exact_rust_sources)]
    #[test]
    fn a_canvas_shows_the_answers_of_the_crate_that_draws_it() {
        use exact_engine_api::Reply;
        use exact_plan::Value;
        let plan = contract::compile(
            r#"component App:
  state page = 1
  action next:
    page = page + 1
  resource article = articles(page) as shape string
  view:
    column:
      canvas surface=mark(article) width=80 height=20:
        text article
      button "Next" press=next
"#,
        )
        .unwrap()
        .encode();
        let (notify, wakes) = std::sync::mpsc::channel();
        let inputs = exact_android::BootInputs::default().with_linked_sources(
            (&["articles"], |wake| {
                Box::new(exact_android::query_worker(wake, |_| {
                    |source, args, _| {
                        assert_eq!(source, "articles");
                        let args = Value::from_bytes(args).unwrap();
                        Reply::Called(Ok(Value::from(format!("read {args:?}")).to_bytes()))
                    }
                }))
            }),
            std::sync::Arc::new(move || notify.send(()).unwrap()),
        );
        let mut session = Session::boot_with_inputs(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            inputs,
        )
        .unwrap();
        session.take_and_acknowledge_delta();
        for page in [1., 2.] {
            if page == 2. {
                let (button, generation) = button_id_and_gen(session.snapshot());
                let revision = session.snapshot().header.revision;
                assert!(session.press(revision, button, generation, 3));
            }
            let answer = format!("read {:?}", Value::list(vec![Value::Number(page)]));
            // Before the worker answers, the canvas does not show this page.
            assert!(!scene_texts(session.snapshot()).contains(&answer));
            wakes
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            assert!(session.owner_wake(4));
            session.take_and_acknowledge_delta();
            assert!(scene_texts(session.snapshot()).contains(&answer));
        }
    }

    #[cfg(all(
        exact_native,
        exact_local_calls,
        feature = "app-modules",
        feature = "ibex-carrier"
    ))]
    #[test]
    fn local_stream_updates_dependent_typescript_in_the_same_delta() {
        use super::wire;
        use exact_plan::Value;

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/native-calls-demo/app.contract");
        let plan = contract::compile_path_source(
            &path,
            r#"use samples from "local/counter"
component App:
  resource raw = samples() as shape string
  derive current = raw == "" ? "initial" : raw
  resource echo = copyText(current) as shape string
  view:
    main:
      text `Direct: ${current}`
      text `Echo: ${echo}`
"#,
        )
        .unwrap();
        let ibc = compile_module(
            "app.ts",
            "export function copyText(value: string): string { return value }",
        )
        .unwrap();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes),
        )
        .unwrap();
        let mut mirror = wire::Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(
            mirror.texts_under(mirror.roots[0]),
            ["Direct: initial", "Echo: initial"]
        );
        let (ticket, _) = wire::local_call(
            &session.take_local_calls(),
            "local/counter",
            "samples",
            Value::list(vec![]),
        );
        for (sequence, text) in [(1, "changed"), (2, "again")] {
            let now_ms = sequence * 10;
            let bytes = Value::from(text).to_bytes();
            assert_eq!(
                session.publish_local_sample(ticket, sequence, &bytes, now_ms),
                Some(exact_engine_api::Verdict::Accepted)
            );
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert_eq!(
                mirror.texts_under(mirror.roots[0]),
                [format!("Direct: {text}"), format!("Echo: {text}")]
            );
            assert_eq!(
                session.publish_local_sample(ticket, sequence, &bytes, now_ms),
                None
            );
            assert!(session.take_and_acknowledge_delta().is_none());
        }
    }

    #[cfg(all(
        exact_native,
        exact_local_calls,
        feature = "app-modules",
        feature = "ibex-carrier"
    ))]
    fn sample_reader(plan: &exact_plan::Plan, source: &str) -> (Session, wire::Mirror, u64) {
        use exact_plan::Value;
        let ibc = compile_module("app.ts", source).unwrap();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes),
        )
        .unwrap();
        #[cfg(exact_app_library)]
        session.install_no_app_libraries(0);
        let mut mirror = wire::Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let frames = session.take_local_calls();
        let mut rest = frames.as_slice();
        let mut reader = None;
        while !rest.is_empty() {
            let size = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize + 4;
            let (id, activation) = wire::local_call(
                &rest[..size],
                "local/counter",
                "samples",
                Value::list(vec![]),
            );
            if activation == u64::MAX {
                reader = Some(id);
            }
            rest = &rest[size..];
        }
        (
            session,
            mirror,
            reader.expect("script must open its own reader"),
        )
    }

    #[cfg(all(
        exact_native,
        exact_local_calls,
        feature = "app-modules",
        feature = "ibex-carrier"
    ))]
    #[test]
    fn script_reads_one_provider_until_end_or_return() {
        use exact_plan::Value;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/native-calls-demo/app.contract");
        let plan = contract::compile_path_source(
            &path,
            r#"use samples from "local/counter"
component App:
  resource raw = samples() as shape string
  resource echo = collect() as shape string
  view:
    text `Echo: ${echo}`
"#,
        )
        .unwrap();
        for finish in ["end", "error", "return"] {
            let source = r#"
let done
function read() { return new Promise(resolve => { done = resolve }) }
export async function collect() {
  const id = __exact_turn_host("@stream local/counter#samples", "{}")
  let text = ""
  for (;;) {
    const value = await read()
    if (value[0] === "!") return text + "!"
    if (!value.length) return text + " end"
    text += value[0]
    if (text === "abc" && FINISH) {
      __exact_turn_host("@close", id)
      return text
    }
    __exact_turn_host("@next", id)
  }
}
export function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "")
  if (!reply) return false
  done(reply[2] === "!" ? ["!"] : JSON.parse(reply.slice(3)))
  return true
}"#
            .replace("FINISH", if finish == "return" { "true" } else { "false" });
            let (mut session, mut mirror, id) = sample_reader(&plan, &source);
            for (i, s) in ["a", "b", "c"].iter().enumerate() {
                let n = i as u64 + 1;
                let bytes = Value::from(*s).to_bytes();
                assert_eq!(
                    session.publish_local_sample(id, n, &bytes, n),
                    Some(exact_engine_api::Verdict::Accepted)
                );
                assert_eq!(session.publish_local_sample(id, n, &bytes, n), None);
                let command = session.take_local_calls();
                let close = finish == "return" && n == 3;
                assert_eq!(command.len(), if close { 12 } else { 20 });
                assert_eq!(&command[4..12], &(-(id as i64)).to_le_bytes());
                if !close {
                    assert_eq!(&command[12..], &2u64.to_le_bytes());
                }
            }
            if finish != "return" {
                let result = if finish == "end" {
                    Ok(vec![])
                } else {
                    Err(Some("Broken"))
                };
                assert!(session.answer_local_call(id, result, 4));
            }
            assert!(!session.complete_local_call(id, None, 5));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            let expected = match finish {
                "end" => "abc end",
                "error" => "abc!",
                _ => "abc",
            };
            assert_eq!(
                mirror.texts_under(mirror.roots[0]),
                [format!("Echo: {expected}")]
            );
        }
    }
    #[cfg(all(
        exact_native,
        exact_local_calls,
        feature = "app-modules",
        feature = "ibex-carrier"
    ))]
    #[test]
    fn generator_waits_for_each_turn_and_keeps_the_last_value_on_failure() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/native-calls-demo/app.contract");
        let plan = contract::compile_path_source(
            &path,
            r#"use samples from "local/counter"
component App:
  resource raw = samples() as shape string
  resource echo = collect() as shape string
  resource copy = copyText(echo) as shape string
  view:
    text `Echo: ${copy} ${failed(echo) ? "failed" : "reading"}`
"#,
        )
        .unwrap();
        let source = r#"
let done
export function copyText(text) { return text }
export async function* collect() {
  const id = __exact_turn_host("@stream local/counter#samples", "{}")
  for (let i = 0; i < 3; i++) {
    const place = await new Promise(resolve => { done = resolve })
    yield String(new Uint8Array(__exact_turn_host("@take", place))[1])
    if (i < 2) __exact_turn_host("@next", id)
  }
  __exact_turn_host("@close", id)
  throw Error("broken")
}
export function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "")
  if (!reply) return false
  done(JSON.parse(reply.slice(3))[0])
  return true
}"#;
        let (mut session, mut mirror, id) = sample_reader(&plan, source);
        for n in 1..=3 {
            let bytes = exact_js_ibex::carrier::arrays::frame(
                &[vec![0xff, n as u8]],
                &exact_plan::Value::from("@0").to_bytes(),
            );
            assert_eq!(
                session.publish_local_sample(id, n, &bytes, n),
                Some(exact_engine_api::Verdict::Accepted)
            );
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert_eq!(
                mirror.texts_under(mirror.roots[0]),
                [format!("Echo: {n} reading")]
            );
            let pull = session.take_local_calls();
            assert_eq!(pull.len(), 12);
            let ticket = u64::from_le_bytes(pull[4..].try_into().unwrap());
            assert!(session.complete_local_call(ticket, Some(vec![]), n));
            let command = session.take_local_calls();
            assert_eq!(&command[4..12], &(-(id as i64)).to_le_bytes());
            if n == 3 {
                assert_eq!(command.len(), 12);
            } else {
                assert_eq!(&command[12..], &2u64.to_le_bytes());
            }
        }
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.texts_under(mirror.roots[0]), ["Echo: 3 failed"]);
        assert!(session.take_local_calls().is_empty());
    }
    /// Answers the calls that wait and returns how many asked for a photo's address.
    #[cfg(all(
        exact_native,
        exact_local_calls,
        exact_canvas_images,
        feature = "ibex-carrier",
        feature = "app-modules"
    ))]
    fn answer_photos(session: &mut Session, mirror: &mut super::wire::Mirror) -> usize {
        use exact_plan::Value;
        let mut asked = 0;
        loop {
            while let Some(delta) = session.take_and_acknowledge_delta() {
                mirror.apply(&delta);
            }
            let calls = session.take_local_calls();
            if calls.is_empty() {
                return asked;
            }
            let mut rest = &calls[..];
            while !rest.is_empty() {
                let (length, next) = rest.split_at(4);
                let length = u32::from_le_bytes(length.try_into().unwrap()) as usize;
                let (call, next) = next.split_at(length);
                rest = next;
                // A call that has ended leaves its ticket alone.
                if call.len() == 8 {
                    continue;
                }
                let ticket = u64::from_le_bytes(call[..8].try_into().unwrap());
                let names = |text: &str| call.windows(text.len()).any(|at| at == text.as_bytes());
                let answer = if names("openSession") {
                    Value::from("first")
                } else if names("signOut") {
                    Value::Bool(true)
                } else if names("listNotes") {
                    Value::list(vec![])
                } else if names("listPhotos") {
                    Value::list(vec![Value::from("a.jpg"), Value::from("b.jpg")])
                } else {
                    assert!(names("photoUrl"));
                    asked += 1;
                    Value::from(format!("https://project.supabase.co/{ticket}").as_str())
                };
                assert!(session.complete_local_call(ticket, Some(answer.to_bytes()), 2));
            }
        }
    }

    #[cfg(all(
        exact_native,
        exact_local_calls,
        exact_canvas_images,
        feature = "ibex-carrier",
        feature = "app-modules"
    ))]
    #[test]
    fn a_photo_that_fails_gets_one_new_address_until_it_loads() {
        use exact_scene::NativeEvent::{ImageError, Load};
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/supabase/app.contract");
        let plan = contract::compile_path(&source).unwrap();
        let ibc = compile_module("app.ts", "export function sendBatch() {}").unwrap();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes),
        )
        .unwrap();
        session.set_test_clock_ms(0.0);
        let mut mirror = super::wire::Mirror::default();
        assert_eq!(answer_photos(&mut session, &mut mirror), 0);
        let start = session.next_deadline().unwrap();
        session.set_test_clock_ms(start.at_ms);
        session.wake_deadline(start.token, 1);
        assert_eq!(answer_photos(&mut session, &mut mirror), 2);

        let happens = |session: &mut Session, mirror: &super::wire::Mirror, id: &str, event| {
            let node = mirror.by_test_id(id).unwrap();
            let generation = mirror.nodes[&node].generation;
            let event = event as u32;
            assert!(session.native_event(
                mirror.revision,
                node,
                generation,
                event,
                String::new(),
                2
            ));
        };
        let shown = |mirror: &super::wire::Mirror| {
            mirror.nodes[&mirror.by_test_id("image-a.jpg").unwrap()]
                .image_url
                .clone()
        };
        // An address that fails again right away is not asked for in a loop.
        for (event, asks) in [(ImageError, 2), (ImageError, 0), (Load, 0), (ImageError, 2)] {
            let before = shown(&mirror);
            happens(&mut session, &mirror, "image-a.jpg", event);
            assert_eq!(answer_photos(&mut session, &mut mirror), asks, "{event:?}");
            assert_eq!(shown(&mirror) != before, asks != 0);
        }

        // The failures of both photos ask once for each address.
        happens(&mut session, &mirror, "image-a.jpg", Load);
        answer_photos(&mut session, &mut mirror);
        for id in ["image-a.jpg", "image-b.jpg"] {
            happens(&mut session, &mirror, id, ImageError);
        }
        assert_eq!(answer_photos(&mut session, &mut mirror), 2);

        // The next person can have the same photo.
        for id in ["leave", "start"] {
            let node = mirror.by_test_id(id).unwrap();
            assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, 3));
            answer_photos(&mut session, &mut mirror);
        }
        let before = shown(&mirror);
        happens(&mut session, &mirror, "image-a.jpg", ImageError);
        assert_eq!(answer_photos(&mut session, &mut mirror), 2);
        assert_ne!(shown(&mirror), before);
    }

    #[cfg(all(
        exact_native,
        exact_local_calls,
        feature = "app-modules",
        feature = "ibex-carrier"
    ))]
    #[test]
    fn a_failure_keeps_its_code_through_typescript() {
        use super::wire;
        use exact_plan::Value;

        let app = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("app.json", r#"{"app":{"id":"example.probe","name":"Probe"},"packages":["local/probe"]}"#),
            ("modules/probe/module.contract", "module:\n  async read(label: string) -> string\n"),
            ("app.ts", "import { read } from \"local/probe\"\nexport function ask(): Promise<string> { return read({ label: \"A\" }) }"),
            ("app.contract", r#"component App:
  mutation asked as shape string
  action press:
    send asked = ask()
  view:
    button press=press testId="ask":
      text `${asked ?? "none"} ${failure(asked)?.code ?? "no code"}`
"#),
        ] {
            let path = app.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
        // What `exact-ts-build` makes of the import above. This host takes arrays, so it opens a
        // request for them.
        let ibc = compile_module(
            "app.ts",
            r#"let settle
export function ask() {
  __exact_turn_host("@open", "")
  __exact_turn_host("local/probe#read", JSON.stringify({ label: "A" }))
  return new Promise((resolve, reject) => { settle = { resolve, reject } })
}
export function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "")
  if (!reply) return false
  const text = reply.slice(3)
  if (reply[2] === "!") settle.reject(Object.assign(new Error("refused"), { code: text.split(" ")[0] }))
  else settle.resolve(JSON.parse(text))
  return true
}"#,
        )
        .unwrap();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc.bytes),
        )
        .unwrap();
        let mut mirror = wire::Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        for (answer, text) in [
            (Ok(Value::from("A").to_bytes()), "A no code"),
            (Err(Some("PermissionDenied")), "A PermissionDenied"),
            (Err(Some("Unavailable Try later")), "A Unavailable"),
        ] {
            let node = mirror.by_test_id("ask").unwrap();
            let generation = mirror.nodes[&node].generation;
            assert!(session.press(mirror.revision, node, generation, 1));
            let (ticket, _) = wire::local_call(
                &session.take_local_calls(),
                "local/probe",
                "read",
                Value::list(vec![Value::record(vec![Value::from("A")])]),
            );
            assert!(session.answer_local_call(ticket, answer, 2));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert_eq!(mirror.texts_under(mirror.roots[0]), [text]);
        }
    }

    #[test]
    fn http_to_source_to_http_chain_pumps_without_extra_events() {
        const CHAIN_CONTRACT: &str = r#"
type Box = { value: string }

source fetchSeed() -> Box:
  url "https://api.example/seed"

source fetchDetail(slug: string) -> Box:
  url "https://api.example/items/{slug}"

component ChainApp:
  resource seed = fetchSeed() as shape Box else empty()
  resource slug = greet(seed.value) when seed.value != "" as shape Box else empty()
  resource detail = fetchDetail(slug.value) when slug.value != "" as shape Box else empty()
  view:
    column:
      text `Detail: ${detail.value}`
"#;
        #[cfg(feature = "ibex-carrier")]
        const CHAIN_TS: &str = r#"
export function greet(seed: string): { value: string } {
  return { value: seed ? seed.trim().toUpperCase() : "" };
}
"#;
        let plan = contract::compile(CHAIN_CONTRACT)
            .expect("compile chain contract")
            .encode();
        let inputs = exact_android::BootInputs {
            #[cfg(feature = "ibex-carrier")]
            ibc: Some(
                compile_module("app.ts", CHAIN_TS)
                    .expect("compile chain ts")
                    .bytes,
            ),
            ..Default::default()
        };
        #[cfg(exact_rust_sources)]
        let (notify, wakes) = std::sync::mpsc::channel();
        #[cfg(exact_rust_sources)]
        let inputs = inputs.with_linked_sources(
            exact_android_source_factory(),
            std::sync::Arc::new(move || {
                notify.send(std::thread::current().id()).unwrap();
            }),
        );
        let mut session = Session::boot_with_inputs(
            &plan,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            inputs,
        )
        .expect("boot chain session");
        let reqs1 = session.take_http_requests();
        assert_eq!(reqs1.len(), 1, "expected initial seed HTTP request");
        assert_eq!(reqs1[0].url, "https://api.example/seed");
        #[cfg(exact_rust_sources)]
        assert!(!session.owner_wake(1), "idle resume requested a drain");

        assert!(session.complete_http(
            reqs1[0].id,
            200,
            vec![("content-type".into(), "application/json".into())],
            br#"{"value":"alpha"}"#.to_vec(),
            10,
        ));
        #[cfg(exact_rust_sources)]
        {
            session.take_and_acknowledge_delta();
            assert!(session.take_http_requests().is_empty());
            let worker = wakes
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            assert_ne!(worker, std::thread::current().id());
            assert!(session.owner_wake(15));
            assert!(!session.owner_wake(16), "duplicate wake requested a drain");
        }
        let reqs2 = session.take_http_requests();
        assert_eq!(reqs2.len(), 1, "source reply must queue the detail request");
        assert_eq!(reqs2[0].method, "GET");
        assert_eq!(reqs2[0].url, "https://api.example/items/ALPHA");

        assert!(session.complete_http(
            reqs2[0].id,
            200,
            vec![("content-type".into(), "application/json".into())],
            br#"{"value":"loaded-ok"}"#.to_vec(),
            20,
        ));
        assert!(session.take_and_acknowledge_delta().is_some());
        let texts = scene_texts(session.snapshot());
        assert!(
            texts.iter().any(|t| t == "Detail: loaded-ok"),
            "follow-on HTTP response must land; got {texts:?}"
        );
        #[cfg(exact_rust_sources)]
        {
            drop(session);
            assert_eq!(
                wakes.recv_timeout(std::time::Duration::from_secs(5)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            );
        }
    }

    #[cfg(exact_rust_sources)]
    #[test]
    fn switching_queries_cancels_only_the_revoked_worker_ticket() {
        let plan = contract::compile(NOTES_CONTRACT).unwrap().encode();
        let mut session = open_linked(&plan, &["summarizeNote"]).unwrap();
        let [old]: [_; 1] = session.take_source_calls(1).try_into().unwrap();
        assert!(session.take_and_acknowledge_delta().is_some());
        let (id, generation) = button_id_and_gen(session.snapshot());
        assert!(session.press(session.snapshot().header.revision, id, generation, 2));
        let [new]: [_; 1] = session.take_source_calls(3).try_into().unwrap();
        assert_ne!(old.capability.ticket(), new.capability.ticket());
        assert_eq!(session.take_source_cancels(), [old.capability.ticket()]);
        assert!(session.take_source_cancels().is_empty());
        assert_eq!(
            session.complete_source(&old.capability, Ok(Vec::new()), 4),
            exact_engine_api::Verdict::Cancelled
        );
        session.take_and_acknowledge_delta();
        let (id, generation) = button_id_and_gen(session.snapshot());
        assert!(session.press(session.snapshot().header.revision, id, generation, 5));
        assert_eq!(
            session.complete_source(&new.capability, Ok(Vec::new()), 6),
            exact_engine_api::Verdict::Cancelled
        );
        assert!(
            session.take_source_cancels().is_empty(),
            "the worker already observed the cancellation on delivery"
        );
    }

    const AUTH_CONTRACT: &str = r#"
routes nav
  home "/home" Home
    secret "/secret" Secret window=reuse
      when signedIn else redirect login
  login "/login" Login
  notfound NotFound

type Secret = { token: string }
type Banner = { title: string }

source fetchSecretHttp() -> Banner
  url "https://api.example/secret-http"

source fetchLoginBanner() -> Banner
  url "https://api.example/login-banner"

component App
  state signedIn = true
  action signOut
    signedIn = false
    nav = reset(nav, "/login")
  provide
    signOut = signOut
  view
    main width="100%" height="100%"
      outlet

component Home
  inject
    signOut: action
  view
    column
      button press=signOut testId="sign-out"
        text "Sign out"

component Secret
  resource secret = loadSecret("/secret") as shape Secret else empty()
  resource secretHttp = fetchSecretHttp() as shape Banner else empty()
  view
    column
      text `Secret: ${secret.token}`
      text secretHttp.title

component Login
  resource loginBanner = fetchLoginBanner() as shape Banner else empty()
  view
    text loginBanner.title

component NotFound
  view
    text "NotFound"
"#;

    #[cfg(exact_rust_sources)]
    #[test]
    fn a_sibling_sign_out_revokes_a_worker_call_before_its_reply_lands() {
        use exact_android::window::AndroidApp;
        use exact_engine_api::Verdict;
        let plan = contract::compile(AUTH_CONTRACT).unwrap().encode();
        // The reply can arrive on the wake, on another owner turn, or with no fence wake.
        type Turn = fn(&mut Session);
        let turns: [Turn; 3] = [
            |session| assert!(session.owner_wake(20)),
            |session| assert!(session.take_source_calls(20).is_empty()),
            |_| {},
        ];
        for turn in turns {
            let app = AndroidApp::from_bytes(&plan).unwrap();
            let open = |id, primary, url| {
                let inputs = exact_android::BootInputs {
                    rust_sources: &["loadSecret"],
                    ..Default::default()
                };
                Session::new_in_app_with_hook(
                    &app,
                    id,
                    primary,
                    !primary,
                    url,
                    None,
                    inputs,
                    viewport(),
                    SafeAreaInsets::default(),
                    FixedMeasure,
                    || {},
                    |_| Ok(()),
                )
                .unwrap()
            };
            let mut first = open(1, true, "/home");
            let mut second = open(2, false, "/secret");
            let [call]: [_; 1] = second.take_source_calls(1).try_into().unwrap();
            assert!(first.take_and_acknowledge_delta().is_some());
            assert!(second.take_and_acknowledge_delta().is_some());

            let (id, generation) = button_id_and_gen(first.snapshot());
            assert!(first.press(first.snapshot().header.revision, id, generation, 10));
            assert_eq!(app.auth_epoch(), 1);

            turn(&mut second);
            let secret = exact_plan::Value::record(vec![exact_plan::Value::str("TOP_SECRET")]);
            let verdict = second.complete_source(&call.capability, Ok(secret.to_bytes()), 21);
            assert!(
                matches!(verdict, Verdict::StaleGeneration | Verdict::Cancelled),
                "{verdict:?}"
            );
            assert!(second.take_and_acknowledge_delta().is_some());
            let texts = scene_texts(second.snapshot());
            assert!(!texts.iter().any(|t| t.contains("Secret")), "{texts:?}");
        }
    }

    #[cfg(feature = "ibex-carrier")]
    #[test]
    fn ibex_delivery_syncs_sibling_window_auth_epoch() {
        use exact_core_engine::ibex_carrier::drive_ibex_calls_with_fence;
        use exact_core_engine::{CoreEngine, ExactApp, HostInputs};
        use exact_core_plan::StyleColumn;
        use exact_engine_api::{
            Answered, Engine, Event, Metrics, Question, StyledPlatform, Verdict,
        };
        use exact_js_api::EngineConfig;
        use exact_loader::{Exchange, Loader, Request, Transport};
        use std::sync::Arc;

        struct FixedPlatform;
        impl StyledPlatform for FixedPlatform {
            fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
                let size = r.runs.first().map_or(16.0, |run| run.style.font_size);
                let chars: usize = r.runs.iter().map(|run| run.text.chars().count()).sum();
                Metrics::new(chars as f32 * size * 0.5, size * 1.2, size * 0.8)
            }
        }

        #[derive(Default)]
        struct RecordingTransport {
            started: Vec<String>,
            aborted: usize,
        }
        impl Transport for RecordingTransport {
            fn start(&mut self, _exchange: Exchange, request: &Request) {
                self.started.push(request.url.clone());
            }
            fn abort(&mut self, _exchange: &Exchange) {
                self.aborted += 1;
            }
        }

        const AUTH_TS: &str = r#"
export function loadSecret(path: string): { token: string } {
  return { token: path === "/secret" ? "TOP_SECRET" : "NONE" };
}
"#;
        let plan = contract::compile(AUTH_CONTRACT).expect("compile auth contract");
        let ibc = compile_module("app.ts", AUTH_TS).expect("compile auth ts");
        let app = Arc::new(ExactApp::new(plan));

        let mut win1 = CoreEngine::new(
            app.plan().clone(),
            1,
            HostInputs {
                viewport: viewport(),
                platform: Box::new(FixedPlatform),
                column: StyleColumn::Web,
            },
        )
        .expect("win1");
        win1.attach_app(Arc::clone(&app), true, || {});
        let mut win2 = CoreEngine::new(
            app.plan().clone(),
            2,
            HostInputs {
                viewport: viewport(),
                platform: Box::new(FixedPlatform),
                column: StyleColumn::Web,
            },
        )
        .expect("win2");
        win2.attach_app(Arc::clone(&app), false, || {});
        win1.open("/home").expect("open win1");
        let _ = win1.take_revision();
        win2.open_rooted("/secret").expect("open win2");
        let _ = win2.take_revision();
        let mut carrier2 = win2
            .open_ibex_carrier(ibc.bytes, EngineConfig::default())
            .expect("carrier2");
        let mut loader2 = Loader::new(1024 * 1024);
        let mut transport2 = RecordingTransport::default();
        let _ = loader2.pump(&mut win2, &mut transport2, 1);
        assert_eq!(transport2.started, vec!["https://api.example/secret-http"]);

        // Primary window signs out (advancing shared auth_epoch) BEFORE win2 answers its call.
        let sign_out_id = match win1
            .sync(Question::Find {
                test_id: "sign-out".into(),
            })
            .expect("find sign-out")
        {
            Answered::Node(Some(id)) => id,
            other => panic!("missing sign-out button: {other:?}"),
        };
        assert_eq!(
            win1.post(Event::Press { node: sign_out_id }),
            Verdict::Queued
        );
        assert_eq!(win1.run(), Verdict::Accepted);
        assert_eq!(app.auth_epoch(), 1);

        // Driving win2 after sibling sign-out must sync the shared auth fence BEFORE
        // releasing calls, report fenced=true even when verdicts is empty, and allow
        // the follow-up loader.pump to abort stale HTTP work and start /login HTTP loads.
        let (verdicts, fenced) = drive_ibex_calls_with_fence(&mut win2, &mut carrier2);
        assert!(
            verdicts.is_empty(),
            "sync_auth_fence must cancel pre-sign-out calls before JS execution; verdicts={verdicts:?}"
        );
        assert!(
            fenced,
            "drive_ibex_calls_with_fence must signal when sync_auth_fence fired"
        );
        assert_eq!(
            win2.url(),
            "/login",
            "drive_ibex_calls_with_fence must sync sibling auth fence to /login"
        );
        let _ = loader2.pump(&mut win2, &mut transport2, 2);
        assert_eq!(
            transport2.aborted, 1,
            "trailing loader.pump must abort stale pre-fence HTTP request"
        );
        assert_eq!(
            transport2.started,
            vec![
                "https://api.example/secret-http",
                "https://api.example/login-banner",
            ],
            "trailing loader.pump must issue post-fence /login HTTP request"
        );
    }
}
