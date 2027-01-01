//! Tests for the single unified windowless Apple compiled-code path (`run_apple_background` /
//! `exact_library_background_run`) on both `background_tasks` and `live_activities` `press`
//! handlers (LLP 1266.003, LLP 1279).

use super::tests::MemNativeSecrets;
use super::*;
use exact_app::{files, secrets, Error};
use exact_library_session::NoNetwork;
use exact_service_files::AppFolders;
use exact_service_secrets::native::{NativeSecretStore, SecretOptions};
use std::cell::RefCell;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn windowless_background_and_press_handlers_have_services_budget_expiration_and_seeded_faults() {
    /// A handler that never answers connects to the address in its first argument. The app holds
    /// the connection, which ends when the app is dropped.
    #[derive(Default)]
    struct WindowlessApp {
        watched: RefCell<Option<TcpStream>>,
    }

    impl exact_app::__private::App for WindowlessApp {
        fn call(
            self: Rc<Self>,
            source: &str,
            args: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match (source.as_str(), &args[..]) {
                    ("bgSleep", []) => {
                        exact_app::sleep(Duration::from_millis(20)).await;
                        Ok(exact_app::__private::Value::Text("done".into()).into())
                    }
                    ("pressSleep", [a, n, v]) => {
                        exact_app::sleep(Duration::from_millis(20)).await;
                        let (a, n, v) = (
                            a.text().unwrap_or(""),
                            n.text().unwrap_or(""),
                            v.text().unwrap_or(""),
                        );
                        Ok(exact_app::__private::Value::Text(format!("{a}:{n}:{v}:done")).into())
                    }
                    ("bgSecretFile", []) => {
                        let secret = secrets::read("api.token")
                            .await?
                            .ok_or_else(|| Error::code("E_MISSING", "missing secret"))?;
                        let dirs = files::dirs().await?;
                        let text = std::fs::read_to_string(dirs.data.join("state.txt"))
                            .map_err(|e| Error::code("E_IO", e.to_string()))?;
                        Ok(exact_app::__private::Value::Text(format!(
                            "{}:{text}",
                            String::from_utf8_lossy(&secret)
                        ))
                        .into())
                    }
                    ("pressSecretFile", [a, n, v]) => {
                        let secret = secrets::read("api.token")
                            .await?
                            .ok_or_else(|| Error::code("E_MISSING", "missing secret"))?;
                        let dirs = files::dirs().await?;
                        let text = std::fs::read_to_string(dirs.data.join("state.txt"))
                            .map_err(|e| Error::code("E_IO", e.to_string()))?;
                        let (a, n, v) = (
                            a.text().unwrap_or(""),
                            n.text().unwrap_or(""),
                            v.text().unwrap_or(""),
                        );
                        Ok(exact_app::__private::Value::Text(format!(
                            "{a}:{n}:{v}:{}:{text}",
                            String::from_utf8_lossy(&secret)
                        ))
                        .into())
                    }
                    ("bgHang", [address]) | ("pressHang", [address, _, _]) => {
                        let stream = TcpStream::connect(address.text().unwrap()).unwrap();
                        *self.watched.borrow_mut() = Some(stream);
                        std::future::pending::<()>().await;
                        unreachable!()
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    unsafe extern "C" fn entry(_: *const abi::Platform) -> *const abi::Library {
        // The host keeps the library for as long as the process runs.
        Box::leak(Box::new(exact_app::__private::library::<WindowlessApp>(
            exact_app::__private::exports(&[
                "bgSleep",
                "pressSleep",
                "bgSecretFile",
                "pressSecretFile",
                "bgHang",
                "pressHang",
            ]),
            &[],
        )))
    }

    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(data_dir.join("state.txt"), "saved-file").unwrap();

    let mem_secrets = Arc::new(MemNativeSecrets::default());
    mem_secrets
        .write("api.token", b"top-secret", &SecretOptions::default())
        .unwrap();

    let config = AppleServiceConfig {
        life: None,
        background: None,
        platform_main: None,
        packages: None,
        access_group: None,
        la_host: None,
        secrets_override: Some(mem_secrets.clone()),
        folders: Some(AppFolders {
            data: data_dir.clone(),
            caches: tmp.path().join("caches"),
            temp: tmp.path().join("temp"),
            shared: None,
            assets: None,
        }),
        picker: None,
    };

    let entries: &'static [abi::Entry] = &[entry as abi::Entry];
    let libraries = AppLibraries::linked(entries, "secret.keep api.token");
    let plan = contract::compile(
        r#"component App:
  resource s = bgSleep() as shape string else empty()
  resource p = pressSleep("act-7", "tap", "go") as shape string else empty()
  view:
    column:
      text s
      text p
"#,
    )
    .unwrap();
    let empty_args = Value::list(Vec::new()).to_bytes();
    let press_args = Value::list(vec![
        Value::str("act-7"),
        Value::str("tap"),
        Value::str("go"),
    ])
    .to_bytes();

    // 1. Both handler kinds sleep 20 ms and answer.
    for (handler, args, want) in [
        ("bgSleep", empty_args.as_slice(), "done"),
        ("pressSleep", press_args.as_slice(), "act-7:tap:go:done"),
    ] {
        let t0 = Instant::now();
        let ans = run_apple_background(
            &libraries,
            Some(&plan),
            handler,
            args,
            Duration::from_secs(3),
            None,
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap()
        .unwrap();
        assert!(
            t0.elapsed() >= Duration::from_millis(15),
            "{handler} must actually sleep 20 ms"
        );
        assert_eq!(Value::from_bytes(ans.bytes()).unwrap().as_str(), Some(want));
    }

    // 2. Both handler kinds read a stored secret and a file from app folders.
    for (handler, args, want) in [
        (
            "bgSecretFile",
            empty_args.as_slice(),
            "top-secret:saved-file",
        ),
        (
            "pressSecretFile",
            press_args.as_slice(),
            "act-7:tap:go:top-secret:saved-file",
        ),
    ] {
        let ans = run_apple_background(
            &libraries,
            Some(&plan),
            handler,
            args,
            Duration::from_secs(3),
            None,
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(Value::from_bytes(ans.bytes()).unwrap().as_str(), Some(want));
    }

    // 3. Both handler kinds stop at the time budget and at an OS expiration. Each stop drops the
    // app, which ends its connection.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let listed = |words: &[&str]| {
        let words = words.iter().map(|word| Value::from(*word));
        Value::list(words.collect()).to_bytes()
    };
    for (handler, args) in [
        ("bgHang", listed(&[&address])),
        ("pressHang", listed(&[&address, "tap", "go"])),
    ] {
        for expires in [false, true] {
            let cancel = BackgroundCancel::new();
            let connections = server.try_clone().unwrap();
            let expiration = expires.then(|| cancel.clone());
            let watcher = std::thread::spawn(move || {
                let (stream, _) = connections.accept().unwrap();
                if let Some(cancel) = expiration {
                    cancel.cancel();
                }
                stream
            });
            let begun = Instant::now();
            let outcome = run_apple_background(
                &libraries,
                Some(&plan),
                handler,
                &args,
                Duration::from_secs(if expires { 10 } else { 1 }),
                expires.then_some(cancel),
                &config,
                AppleBackgroundNet::default(),
            )
            .unwrap();
            assert!(outcome.is_err(), "{handler} must stop, expires={expires}");
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "{handler} took {:?}, expires={expires}",
                begun.elapsed()
            );
            let mut stream = watcher.join().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let ended = stream.read(&mut [0]);
            assert_eq!(ended.unwrap(), 0, "{handler} must release its app");
        }
    }

    // 4. W1 seeded faults:
    // 4a. Running without services (as the deleted `library_background.rs` did) fails both
    //     sleep (timers never fire -> hits budget) and secret+file reads immediately.
    let (raw_lib, _) = unsafe { libraries.open_source(&abi::Platform::NONE, "bgSleep") }.unwrap();
    assert!(
        run_background_task(
            raw_lib,
            NoNetwork,
            Some(&plan),
            "bgSleep",
            &empty_args,
            Duration::from_millis(60),
            None,
        )
        .is_err(),
        "seeded no-services fault: sleep without timers must fail"
    );
    let (raw_lib, _) =
        unsafe { libraries.open_source(&abi::Platform::NONE, "bgSecretFile") }.unwrap();
    assert!(
        run_background_task(
            raw_lib,
            NoNetwork,
            Some(&plan),
            "bgSecretFile",
            &empty_args,
            Duration::from_secs(2),
            None,
        )
        .is_err(),
        "seeded no-services fault: secret+file without services must fail"
    );
    // 4b. Seeded missing secret grant refuses secret read on both handler kinds.
    let ungranted = AppLibraries::linked(entries, "");
    for (handler, args) in [
        ("bgSecretFile", empty_args.as_slice()),
        ("pressSecretFile", press_args.as_slice()),
    ] {
        let res = run_apple_background(
            &ungranted,
            Some(&plan),
            handler,
            args,
            Duration::from_secs(2),
            None,
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap();
        assert!(
            res.is_err(),
            "seeded missing secret.keep grant must refuse {handler}"
        );
    }
    // 4c. Seeded missing file refuses file read on both handler kinds.
    std::fs::remove_file(data_dir.join("state.txt")).unwrap();
    for (handler, args) in [
        ("bgSecretFile", empty_args.as_slice()),
        ("pressSecretFile", press_args.as_slice()),
    ] {
        let res = run_apple_background(
            &libraries,
            Some(&plan),
            handler,
            args,
            Duration::from_secs(2),
            None,
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap();
        assert!(res.is_err(), "seeded missing file must fail {handler}");
    }
    // 4d. Seeded pre-cancelled handle and zero budget refuse immediately before running.
    let pre_cancelled = BackgroundCancel::new();
    pre_cancelled.cancel();
    assert!(
        run_apple_background(
            &libraries,
            Some(&plan),
            "bgSleep",
            &empty_args,
            Duration::from_secs(2),
            Some(pre_cancelled),
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap()
        .is_err(),
        "pre-cancelled wake must fail immediately"
    );
    assert!(
        run_apple_background(
            &libraries,
            Some(&plan),
            "bgSleep",
            &empty_args,
            Duration::ZERO,
            None,
            &config,
            AppleBackgroundNet::default(),
        )
        .unwrap()
        .is_err(),
        "zero time budget must fail immediately"
    );
}
