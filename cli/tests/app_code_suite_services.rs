//! Step 5a and Step 5b hostless compiled app-code service and networking tests
//! (LLP 1279 step 5).

use super::{
    assert_all_tests_passed, assert_seeded_mistakes_caught, check_suite_layout, exact, lang_file,
    manifest_extra_files, run_cell, stage_cell, suite_root, SHARED_FILES, SUITE_LANGUAGES,
};
use exact_library_build::capabilities;
use std::fs;

#[test]
fn seeded_suite_completeness_refuses_missing_and_orphan_programs() {
    let copy_suite = || {
        let tmp = tempfile::tempdir().unwrap();
        for cap in capabilities::CAPABILITIES.iter().filter(|c| c.suite) {
            let dst = tmp.path().join(cap.id);
            fs::create_dir_all(&dst).unwrap();
            let src = suite_root().join(cap.id);
            for name in SHARED_FILES {
                fs::copy(src.join(name), dst.join(name)).unwrap();
            }
            for &lang in SUITE_LANGUAGES {
                let file = lang_file(lang);
                fs::copy(src.join(file), dst.join(file)).unwrap();
            }
            for extra in manifest_extra_files(&src, None) {
                fs::copy(src.join(&extra), dst.join(&extra)).unwrap();
            }
        }
        tmp
    };

    // Seed 1: missing program for a table cell.
    let missing = copy_suite();
    fs::remove_file(missing.path().join("resource/app.c")).unwrap();
    let err = check_suite_layout(missing.path()).unwrap_err();
    assert!(err.contains("resource") && err.contains("app.c"), "{err}");

    // Seed 2: orphan program with no cell in the table.
    let orphan = copy_suite();
    fs::write(orphan.path().join("resource/app.py"), "# orphan\n").unwrap();
    let err = check_suite_layout(orphan.path()).unwrap_err();
    assert!(
        err.contains("app.py") && err.contains("no matching cell"),
        "{err}"
    );

    // Seed 3: orphan capability folder with no suite = true row.
    let extra = copy_suite();
    fs::create_dir_all(extra.path().join("unknown_cap")).unwrap();
    let err = check_suite_layout(extra.path()).unwrap_err();
    assert!(err.contains("unknown_cap"), "{err}");
}

#[test]
#[ignore = "compiles app code to verify seeded Step 5a/5b suite failures; scheduled by app-library-suite"]
fn seeded_mistakes_fail_each_service_and_socket_suite_row() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("timers", "rust", "slept:{want}", "wrong:{want}"),
        ("timers", "c", "\"timed-out\"", "\"finished\""),
        ("life", "rust", "\"foreground\"", "\"background\""),
        ("life", "c", "\"life-ok\"", "\"life-bad\""),
        ("secrets", "rust", "72 * 1024", "16 * 1024"),
        ("secrets", "c", "\"keys-ok\"", "\"keys-bad\""),
        ("files", "rust", "b\"from-files\"", "b\"wrong-data\""),
        ("files", "c", "\"from-files\"", "\"wrong-data\""),
        ("background", "rust", "b\"bg-done\"", "b\"bg-wrong\""),
        ("background", "c", "\"bg-done\"", "\"bg-wrong\""),
        ("http_stream", "rust", "{out}:eof", "{out}:bad"),
        ("http_stream", "c", "\":eof\"", "\":bad\""),
        (
            "http_upload",
            "rust",
            "b\"{\\\"part\\\":\\\"A-\"",
            "b\"{\\\"part\\\":\\\"X-\"",
        ),
        (
            "http_upload",
            "c",
            "\"{\\\"part\\\":\\\"A-\"",
            "\"{\\\"part\\\":\\\"X-\"",
        ),
        (
            "http_transfer",
            "rust",
            "found:{state}:{body}",
            "wrong:{state}:{body}",
        ),
        ("http_transfer", "c", "\"found:\"", "\"wrong:\""),
        (
            "websocket",
            "rust",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        ("websocket", "c", "\"ping-from-app\"", "\"wrong-from-app\""),
        ("tcp_udp", "rust", "b\"hello-tcp\"", "b\"wrong-tcp\""),
        ("tcp_udp", "c", "\"hello-tcp\"", "\"wrong-tcp\""),
        ("timers", "cpp", "\"timed-out\"", "\"finished\""),
        ("timers", "zig", "\"timed-out\"", "\"finished\""),
        ("timers", "laser", "\"timed-out\"", "\"finished\""),
        ("timers", "blood", "\"timed-out\"", "\"finished\""),
        ("life", "cpp", "\"life-ok\"", "\"life-bad\""),
        ("life", "zig", "\"life-ok\"", "\"life-bad\""),
        ("life", "laser", "\"life-ok\"", "\"life-bad\""),
        ("life", "blood", "\"life-ok\"", "\"life-bad\""),
        ("secrets", "cpp", "\"keys-ok\"", "\"keys-bad\""),
        ("secrets", "zig", "\"keys-ok\"", "\"keys-bad\""),
        ("secrets", "laser", "\"keys-ok\"", "\"keys-bad\""),
        ("secrets", "blood", "\"keys-ok\"", "\"keys-bad\""),
        ("files", "cpp", "\"from-files\"", "\"wrong-data\""),
        ("files", "zig", "\"from-files\"", "\"wrong-data\""),
        ("files", "laser", "\"from-files\"", "\"wrong-data\""),
        ("files", "blood", "\"from-files\"", "\"wrong-data\""),
        ("background", "cpp", "\"bg-done\"", "\"bg-wrong\""),
        ("background", "zig", "\"bg-done\"", "\"bg-wrong\""),
        ("background", "laser", "\"bg-done\"", "\"bg-wrong\""),
        ("background", "blood", "\"bg-done\"", "\"bg-wrong\""),
        ("http_stream", "cpp", "\":eof\"", "\":bad\""),
        ("http_stream", "zig", ":eof", ":bad"),
        ("http_stream", "laser", "\":eof\"", "\":bad\""),
        ("http_stream", "blood", ":eof", ":bad"),
        ("http_upload", "cpp", "A-", "X-"),
        ("http_upload", "zig", "A-", "X-"),
        ("http_upload", "laser", "A-", "X-"),
        ("http_upload", "blood", "A-", "X-"),
        ("http_transfer", "cpp", "found:", "wrong:"),
        ("http_transfer", "zig", "found:", "wrong:"),
        ("http_transfer", "laser", "found:", "wrong:"),
        ("http_transfer", "blood", "found:", "wrong:"),
        (
            "websocket",
            "cpp",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        (
            "websocket",
            "zig",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        (
            "websocket",
            "laser",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        (
            "websocket",
            "blood",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        ("tcp_udp", "cpp", "\"hello-tcp\"", "\"wrong-tcp\""),
        ("tcp_udp", "zig", "\"hello-tcp\"", "\"wrong-tcp\""),
        ("tcp_udp", "laser", "\"hello-tcp\"", "\"wrong-tcp\""),
        ("tcp_udp", "blood", "\"hello-tcp\"", "\"wrong-tcp\""),
    ];
    assert_seeded_mistakes_caught(cases);
}

#[test]
fn step5b_suite_rows_pass_hostless_and_tokio_tcp_udp_works_with_cargo_toml() {
    for cap in [
        "http_stream",
        "http_upload",
        "http_transfer",
        "websocket",
        "tcp_udp",
    ] {
        for lang in ["rust", "c"] {
            let staged = stage_cell(cap, lang);
            let env = run_cell(staged.path(), "hostless");
            assert_all_tests_passed(&env, &format!("{cap}/{lang}/hostless"));
        }
    }

    // Author-chosen async runtime (`tokio`) in a real app with `Cargo.toml` running TCP & UDP
    // servers and clients alongside `exact_app::channel` / `wake` and `life::state()`.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{ "app": { "id": "dev.exact.test.tokio-net", "name": "TokioNet" } }"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        "[dependencies]\ntokio = { version = \"1\", features = [\"rt-multi-thread\", \"net\", \"io-util\", \"sync\"] }\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  mutation step as shape string
  action run(op: string):
    send step = tokioNet(op)
  view:
    column:
      text match step { case some(v) => v, case none => "none" } testId="step"
      button "Run" press=run("both") testId="run"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "runs tokio TCP and UDP server and client bridged into Exact":
  tap "run"
  expect text "step" == "tokio-tcp:hi|tokio-udp:hi|foreground"
  expect no failures
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{channel, life, Error};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

struct TokioApp {
    rt: tokio::runtime::Runtime,
}

impl Default for TokioApp {
    fn default() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        Self { rt }
    }
}

exact_app::export!(TokioApp: tokioNet);

impl TokioApp {
    async fn tokio_net(&self, _op: String) -> Result<String, Error> {
        let (tx, mut rx) = channel::<Result<String, String>>(1);
        self.rt.spawn(async move {
            let outcome = async {
                let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                let addr = listener.local_addr().map_err(|e| e.to_string())?;
                let srv = tokio::spawn(async move {
                    let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
                    let mut buf = [0u8; 32];
                    let n = sock.read(&mut buf).await.map_err(|e| e.to_string())?;
                    let mut out = b"tokio-tcp:".to_vec();
                    out.extend_from_slice(&buf[..n]);
                    sock.write_all(&out).await.map_err(|e| e.to_string())?;
                    Ok::<(), String>(())
                });
                let mut cli = TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
                cli.write_all(b"hi").await.map_err(|e| e.to_string())?;
                let mut buf = [0u8; 64];
                let n = cli.read(&mut buf).await.map_err(|e| e.to_string())?;
                srv.await.map_err(|e| e.to_string())??;
                let tcp = String::from_utf8_lossy(&buf[..n]).into_owned();

                let usrv = UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                let uaddr = usrv.local_addr().map_err(|e| e.to_string())?;
                let ucli = UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                ucli.send_to(b"hi", uaddr).await.map_err(|e| e.to_string())?;
                let (un, peer) = usrv.recv_from(&mut buf).await.map_err(|e| e.to_string())?;
                let mut uout = b"tokio-udp:".to_vec();
                uout.extend_from_slice(&buf[..un]);
                usrv.send_to(&uout, peer).await.map_err(|e| e.to_string())?;
                let (rn, _) = ucli.recv_from(&mut buf).await.map_err(|e| e.to_string())?;
                let udp = String::from_utf8_lossy(&buf[..rn]).into_owned();

                Ok::<String, String>(format!("{tcp}|{udp}"))
            }
            .await;
            let _ = tx.try_send(outcome);
        });
        let net = rx
            .recv()
            .await
            .ok_or_else(|| Error::code("E_TOKIO", "channel closed"))?
            .map_err(|e| Error::code("E_TOKIO", e))?;
        let phase = match life::state() {
            life::State::Foreground => "foreground",
            life::State::Background => "background",
        };
        Ok(format!("{net}|{phase}"))
    }
}
"#,
    )
    .unwrap();
    let env = exact(&["test"], dir.path());
    assert_all_tests_passed(&env, "tokio_tcp_udp_with_cargo_toml");
}

/// The C++ compiler reads a source's stream from the type of its method, so the method may be in a
/// namespace or an included file, and may name the stream's type by another name.
#[test]
fn cpp_streams_are_found_however_the_method_is_written() {
    let staged = || {
        let dir = stage_cell("streams", "cpp");
        let code = fs::read_to_string(dir.path().join("app.cpp")).unwrap();
        let export = code.find("\nEXACT_EXPORT(").unwrap() + 1;
        let (app, export) = (code[..export].to_owned(), code[export..].to_owned());
        (dir, app, export)
    };
    let passes = |dir: &tempfile::TempDir, label: &str| {
        assert_all_tests_passed(&run_cell(dir.path(), "hostless"), label);
    };

    let (dir, app, export) = staged();
    let named = app.replacen(
        "struct StreamsApp",
        "namespace feed {\nstruct StreamsApp",
        1,
    );
    let named = format!("{named}}}\nusing feed::StreamsApp;\n{export}");
    fs::write(dir.path().join("app.cpp"), named).unwrap();
    passes(&dir, "in a namespace");

    let (dir, app, export) = staged();
    fs::create_dir(dir.path().join("feed")).unwrap();
    fs::write(dir.path().join("feed/streams_app.hpp"), app).unwrap();
    let code = format!("#include \"feed/streams_app.hpp\"\n{export}");
    fs::write(dir.path().join("app.cpp"), code).unwrap();
    passes(&dir, "in an included file");

    let (dir, app, export) = staged();
    let alias = "template <class T> using Out = exact::EveryStream<T>;\n\nstruct StreamsApp";
    let renamed = app
        .replace("exact::EveryStream<double> out", "Out<double> out")
        .replacen("struct StreamsApp", alias, 1);
    assert_ne!(renamed, app);
    fs::write(dir.path().join("app.cpp"), renamed + &export).unwrap();
    passes(&dir, "under another name");
}
