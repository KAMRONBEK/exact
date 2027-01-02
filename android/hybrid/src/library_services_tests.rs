//! Unit/host integration tests for Android compiled app-code Step 5a services (LLP 1279 step 5).

use super::*;
use exact_app::{background, files, life, secrets, Error, Instant};
use exact_library_session::{
    services::{NativeFileBackend, NativeSecretBackend},
    Carrier, LifeEvent, NoNetwork,
};
use exact_service_files::{
    AppFolders, DirAssetBackend, FileError, PickRequest, PickedBackend, PickedItem,
};
use exact_service_secrets::memory_keys::MemoryHardwareKeys;
use exact_service_secrets::native::{
    GrantedSecrets, NativeSecretStore, SecretError, SecretOptions,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Mutex};

#[derive(Default)]
struct AndroidTestSecrets(Mutex<BTreeMap<String, Vec<u8>>>);

impl NativeSecretStore for AndroidTestSecrets {
    fn read(&self, name: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn write(&self, name: &str, value: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        self.0
            .lock()
            .unwrap()
            .insert(name.to_owned(), value.to_vec());
        Ok(())
    }
    fn delete(&self, name: &str, _: &SecretOptions) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

struct SafTestPicker(Arc<Mutex<Vec<u64>>>);

impl PickedBackend for SafTestPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Ok(vec![PickedItem {
            lease_id: 0,
            bookmark: "content://com.android.providers/doc/42".into(),
            name: "doc.txt".into(),
            is_dir: false,
            path: None,
            fd: None,
        }])
    }
    fn open_picked(&self, uri: &str, _: bool) -> Result<PickedItem, FileError> {
        if !uri.starts_with("content://") {
            return Err(FileError::new("E_INVALID", "expected SAF content URI"));
        }
        #[cfg(unix)]
        let fd = {
            use std::os::fd::IntoRawFd;
            Some(std::fs::File::open("/dev/null").unwrap().into_raw_fd())
        };
        #[cfg(not(unix))]
        let fd = None;
        Ok(PickedItem {
            lease_id: 91,
            bookmark: uri.into(),
            name: "doc.txt".into(),
            is_dir: false,
            path: None,
            fd,
        })
    }
    fn release_picked(&self, lease_id: u64) {
        self.0.lock().unwrap().push(lease_id);
    }
}

#[derive(Default)]
struct AndroidServicesApp;

impl exact_app::__private::App for AndroidServicesApp {
    fn call(
        self: std::rc::Rc<Self>,
        source: &str,
        _: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "timers" => {
                    let t0 = Instant::now();
                    exact_app::sleep(Duration::from_millis(10)).await;
                    let r1 = exact_app::random_array::<16>();
                    let r2 = exact_app::random_array::<16>();
                    Ok(exact_app::__private::Value::Text(format!(
                        "{}:{}",
                        t0.elapsed() >= Duration::from_millis(7),
                        r1 != r2
                    ))
                    .into())
                }
                "life_refuses_bg_task" => {
                    let err = life::begin_background_task("sync").await.unwrap_err();
                    Ok(
                        exact_app::__private::Value::Text(format!("{}:{}", err.code, err.message))
                            .into(),
                    )
                }
                "life_stream" => {
                    let mut s = exact_app::life();
                    let a = s.next().await.unwrap();
                    let b = s.next().await.unwrap();
                    Ok(exact_app::__private::Value::Text(format!("{a:?}:{b:?}")).into())
                }
                "secrets" => {
                    let big = vec![0x5Au8; 80 * 1024];
                    secrets::write("token", &big).await?;
                    let read = secrets::read("token").await?.unwrap();
                    let kopts = secrets::keys::KeyOptions::new();
                    let k1 = secrets::keys::make("sign_key", &kopts).await?;
                    let k2 = secrets::keys::make("peer_key", &kopts).await?;
                    let sig = secrets::keys::sign("sign_key", b"android-msg", &kopts).await?;
                    let s1 = secrets::keys::agree("sign_key", &k2.public_key, &kopts).await?;
                    let s2 = secrets::keys::agree("peer_key", &k1.public_key, &kopts).await?;
                    Ok(exact_app::__private::Value::Text(format!(
                        "len={}:sig={}:ecdh={}",
                        read.len(),
                        !sig.is_empty(),
                        s1 == s2 && s1.len() == 32
                    ))
                    .into())
                }
                "files" => {
                    let dirs = files::dirs().await?;
                    let asset = files::asset_string("info.txt").await?;
                    let picked = files::pick(&files::PickOptions::default()).await?;
                    let opened = files::open_picked(&picked[0].token, false).await?;
                    let fd_ok = match opened.fd {
                        #[cfg(unix)]
                        Some(raw) if raw >= 0 => {
                            use std::os::fd::{FromRawFd, OwnedFd};
                            // SAFETY: `SafTestPicker::open_picked` transfers a real detached fd.
                            drop(unsafe { OwnedFd::from_raw_fd(raw) });
                            true
                        }
                        #[cfg(not(unix))]
                        None => true,
                        _ => false,
                    };
                    opened.close();
                    Ok(exact_app::__private::Value::Text(format!(
                        "has_dirs={}:asset={asset}:fd_ok={fd_ok}",
                        dirs.data.exists()
                    ))
                    .into())
                }
                "bg" => {
                    let avail = background::availability().await?;
                    background::register(
                        "sync",
                        &background::TaskSpec::refresh("bg_wake")
                            .earliest(Duration::from_secs(30))
                            .requires_network(true),
                    )
                    .await?;
                    Ok(exact_app::__private::Value::Text(avail.lifetime).into())
                }
                "bg_wake" => Ok(exact_app::__private::Value::Text("workmanager-ran".into()).into()),
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

fn lib() -> Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let table = LIB.get_or_init(|| {
        exact_app::__private::library::<AndroidServicesApp>(
            exact_app::__private::exports(&[
                "timers",
                "life_refuses_bg_task",
                "life_stream",
                "secrets",
                "files",
                "bg",
                "bg_wake",
            ]),
            &[],
        )
    });
    // SAFETY: static table from `exact_app`.
    unsafe { Library::new(table) }.unwrap()
}

fn ask(carrier: &Carrier, source: &str) -> String {
    let (tx, rx) = mpsc::channel();
    carrier.ask(
        source,
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );
    let bytes = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    Value::from_bytes(bytes.bytes())
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn android_host_services_timers_life_secrets_files_and_workmanager_headless_wake() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = tmp.path().join("assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("info.txt"), "android-asset").unwrap();
    let folders = AppFolders {
        data: tmp.path().join("files"),
        caches: tmp.path().join("cache"),
        temp: tmp.path().join("cache/tmp"),
        shared: None,
        assets: Some(assets_dir.clone()),
    };

    let grants = "secret.keep token\nsecret.keep sign_key\nsecret.keep peer_key\nbackground.sync";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            Arc::new(AndroidTestSecrets::default()),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );
    let released = Arc::new(Mutex::new(Vec::new()));
    let seen_interval = Arc::new(Mutex::new(None));
    let seen_interval_c = seen_interval.clone();
    let bg_hooks = AndroidBackgroundHooks {
        register: Some(Arc::new(
            move |_id, _kind, _src, earliest_ms, _net, _pwr| {
                *seen_interval_c.lock().unwrap() = earliest_ms;
                Ok(())
            },
        )),
        ..AndroidBackgroundHooks::default()
    };

    let carrier = Carrier::start(lib(), |replies| {
        compose_android_services(
            NoNetwork(replies.clone()),
            replies.clone(),
            Some((grants, bg_hooks)),
        )
        .with_secrets(NativeSecretBackend::new(granted))
        .with_files(NativeFileBackend::new(
            folders,
            Arc::new(DirAssetBackend::new(Some(assets_dir))),
            Arc::new(SafTestPicker(released.clone())),
            replies,
        ))
    });

    assert_eq!(ask(&carrier, "timers"), "true:true");
    let refusal = ask(&carrier, "life_refuses_bg_task");
    assert!(refusal.starts_with("E_UNSUPPORTED:"), "{refusal}");
    assert!(refusal.contains("JobScheduler"), "{refusal}");
    assert!(refusal.contains(ANDROID_BEGIN_BG_TASK_REFUSAL), "{refusal}");

    assert_eq!(ask(&carrier, "secrets"), "len=81920:sig=true:ecdh=true");
    assert_eq!(
        ask(&carrier, "files"),
        "has_dirs=true:asset=android-asset:fd_ok=true"
    );
    assert_eq!(ask(&carrier, "bg"), "system-relaunch");
    assert_eq!(*seen_interval.lock().unwrap(), Some(900_000));
    assert!(released.lock().unwrap().contains(&91));

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "life_stream",
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );
    std::thread::sleep(Duration::from_millis(20));
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::BACKGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(bytes.bytes()).unwrap().as_str(),
        Some("Background:MemoryWarning")
    );
    carrier.close();

    let out = run_android_background_task(
        lib(),
        |replies| compose_android_services(NoNetwork(replies.clone()), replies, None),
        None,
        "bg_wake",
        &[],
        Duration::from_secs(3),
        Some(BackgroundCancel::new()),
    )
    .unwrap();
    assert_eq!(
        Value::from_bytes(out.bytes()).unwrap().as_str(),
        Some("workmanager-ran")
    );
}

#[test]
fn android_services_cancel_prompts_pickers_leases_and_reopen_after_reset_and_failure() {
    use exact_library_session::services::LifeBackend;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Condvar;

    struct BlockingSecrets {
        entered: mpsc::Sender<(u64, u64)>,
        state: Mutex<(BTreeSet<(u64, u64)>, Vec<(u64, u64)>)>,
        cond: Condvar,
    }
    impl NativeSecretStore for BlockingSecrets {
        fn read(&self, _: &str, opts: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
            let _ = self.entered.send(opts.scope);
            let mut g = self.state.lock().unwrap();
            while !g.0.contains(&opts.scope) && !g.0.contains(&(opts.scope.0, 0)) {
                g = self.cond.wait(g).unwrap();
            }
            Err(SecretError::new("E_CANCELLED", "biometric cancelled"))
        }
        fn write(&self, _: &str, _: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
            Ok(())
        }
        fn delete(&self, _: &str, _: &SecretOptions) -> Result<(), SecretError> {
            Ok(())
        }
        fn cancel_request(&self, opening: u64, request: u64) {
            let mut g = self.state.lock().unwrap();
            g.0.insert((opening, request));
            g.1.push((opening, request));
            self.cond.notify_all();
        }
        fn cancel_opening(&self, opening: u64) {
            let mut g = self.state.lock().unwrap();
            g.0.insert((opening, 0));
            g.1.push((opening, 0));
            self.cond.notify_all();
        }
    }

    struct BlockingSafPicker {
        entered: mpsc::Sender<(u64, u64)>,
        opened: mpsc::Sender<u64>,
        state: Mutex<(BTreeSet<(u64, u64)>, Vec<(u64, u64)>)>,
        cond: Condvar,
        next_lease: AtomicU64,
        released: mpsc::Sender<u64>,
    }
    impl PickedBackend for BlockingSafPicker {
        fn pick(&self, req: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
            self.pick_for(0, 0, req)
        }
        fn pick_for(
            &self,
            opening: u64,
            request_id: u64,
            _: &PickRequest,
        ) -> Result<Vec<PickedItem>, FileError> {
            let scope = (opening, request_id);
            let _ = self.entered.send(scope);
            let mut g = self.state.lock().unwrap();
            while !g.0.contains(&scope) && !g.0.contains(&(opening, 0)) {
                g = self.cond.wait(g).unwrap();
            }
            Err(FileError::new("E_CANCELLED", "SAF picker cancelled"))
        }
        fn cancel_pick(&self, opening: u64, request_id: u64) {
            let mut g = self.state.lock().unwrap();
            g.0.insert((opening, request_id));
            g.1.push((opening, request_id));
            self.cond.notify_all();
        }
        fn cancel_opening(&self, opening: u64) {
            let mut g = self.state.lock().unwrap();
            g.0.insert((opening, 0));
            g.1.push((opening, 0));
            self.cond.notify_all();
        }
        fn open_picked(&self, uri: &str, _: bool) -> Result<PickedItem, FileError> {
            let lease_id = self.next_lease.fetch_add(1, Ordering::Relaxed);
            let _ = self.opened.send(lease_id);
            Ok(PickedItem {
                lease_id,
                bookmark: uri.into(),
                name: "doc.txt".into(),
                is_dir: false,
                path: None,
                fd: None,
            })
        }
        fn release_picked(&self, lease_id: u64) {
            self.released.send(lease_id).unwrap();
        }
    }

    #[derive(Default)]
    struct LifecycleAndroidApp;
    impl exact_app::__private::App for LifecycleAndroidApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "prompt" => {
                        let opts = secrets::Options::new()
                            .unlock(secrets::UnlockPolicy::UserPresence)
                            .prompt("Unlock");
                        let _ = secrets::read_with("token", &opts).await?;
                        Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                    }
                    "picker" => {
                        let _ = files::pick(&files::PickOptions::default()).await?;
                        Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                    }
                    "hold_all" => {
                        let dirs = files::dirs().await?;
                        let _lease = files::open_picked("content://doc/1", false).await?;
                        let _watch = files::watch(&dirs.data, false).await?;
                        exact_app::sleep(Duration::from_secs(60)).await;
                        Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                    }
                    "fail_panic" => panic!("simulated library crash"),
                    "reopen_ok" => {
                        exact_app::sleep(Duration::from_millis(5)).await;
                        let mut s = exact_app::life();
                        let ev = exact_app::timeout(Duration::from_secs(2), s.next())
                            .await
                            .ok()
                            .flatten();
                        Ok(exact_app::__private::Value::Text(format!("ok:{ev:?}")).into())
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("files");
    std::fs::create_dir_all(&data).unwrap();
    let folders = AppFolders {
        data,
        caches: tmp.path().join("cache"),
        temp: tmp.path().join("cache/tmp"),
        shared: None,
        assets: None,
    };

    let (pr_tx, pr_rx) = mpsc::channel();
    let (pk_tx, pk_rx) = mpsc::channel();
    let (lease_tx, lease_rx) = mpsc::channel();
    // An open still in flight at reset releases its lease on the file worker.
    let (released, release_rx) = mpsc::channel();
    let secrets_store = Arc::new(BlockingSecrets {
        entered: pr_tx,
        state: Mutex::new((BTreeSet::new(), Vec::new())),
        cond: Condvar::new(),
    });
    let picker = Arc::new(BlockingSafPicker {
        entered: pk_tx,
        opened: lease_tx,
        state: Mutex::new((BTreeSet::new(), Vec::new())),
        cond: Condvar::new(),
        next_lease: AtomicU64::new(50),
        released,
    });
    let grants = "secret.keep token";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            secrets_store.clone(),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );

    let table: &'static abi::Library = Box::leak(Box::new(exact_app::__private::library::<
        LifecycleAndroidApp,
    >(
        exact_app::__private::exports(&["prompt", "picker", "hold_all", "fail_panic", "reopen_ok"]),
        &[],
    )));
    let targets: Arc<Mutex<Vec<Replies>>> = Arc::default();
    let targets_c = targets.clone();
    let picker_c = picker.clone();
    let carrier = Carrier::start(unsafe { Library::new(table) }.unwrap(), move |replies| {
        targets_c.lock().unwrap().push(replies.clone());
        compose_android_services(NoNetwork(replies.clone()), replies.clone(), None)
            .with_secrets(NativeSecretBackend::new(granted))
            .with_files(NativeFileBackend::new(
                folders,
                Arc::new(DirAssetBackend::new(None)),
                picker_c,
                replies,
            ))
    });
    let pusher = LifePusher::new(targets);

    // 1. Account change (reset) cancels prompt, picker, lease, watch, and timer.
    let (h_tx, h_rx) = mpsc::channel();
    carrier.ask(
        "hold_all",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = h_tx.send(a);
        },
    );
    carrier.ask("prompt", Value::list(vec![]).to_bytes(), vec![], |_| {});
    carrier.ask("picker", Value::list(vec![]).to_bytes(), vec![], |_| {});
    let lease1 = lease_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op1, _) = pr_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op1_p, _) = pk_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op1, op1_p);
    carrier.reset("the account changed");
    assert!(h_rx.recv_timeout(Duration::from_secs(3)).unwrap().is_err());
    assert!(secrets_store.state.lock().unwrap().1.contains(&(op1, 0)));
    assert!(picker.state.lock().unwrap().1.contains(&(op1, 0)));
    assert_eq!(
        release_rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        lease1
    );

    // 2. Library failure (panic) cleans up the failed opening, then reopens cleanly and still
    //    receives LifePusher events.
    carrier.ask("hold_all", Value::list(vec![]).to_bytes(), vec![], |_| {});
    carrier.ask("prompt", Value::list(vec![]).to_bytes(), vec![], |_| {});
    carrier.ask("picker", Value::list(vec![]).to_bytes(), vec![], |_| {});
    let lease2 = lease_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op2, _) = pr_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op2_p, _) = pk_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op2, op2_p);
    let (crash_tx, crash_rx) = mpsc::channel();
    carrier.ask(
        "fail_panic",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = crash_tx.send(a);
        },
    );
    assert!(crash_rx
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .is_err());
    assert!(secrets_store.state.lock().unwrap().1.contains(&(op2, 0)));
    assert!(picker.state.lock().unwrap().1.contains(&(op2, 0)));
    assert_eq!(
        release_rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        lease2
    );

    // Next call opens a fresh opening and receives LifePusher events!
    let (re_tx, re_rx) = mpsc::channel();
    carrier.ask(
        "reopen_ok",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = re_tx.send(a);
        },
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let reopened = loop {
        pusher.push(LifeEvent {
            kind: abi::life_kind::MEMORY_WARNING,
            task_id: 0,
        });
        if let Ok(ans) = re_rx.recv_timeout(Duration::from_millis(20)) {
            break ans.unwrap();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reopened opening missed LifePusher event"
        );
    };
    assert_eq!(
        Value::from_bytes(reopened.bytes()).unwrap().as_str(),
        Some("ok:Some(MemoryWarning)")
    );

    // 3. Session close cleans up active resources and returns promptly without hanging.
    carrier.ask("hold_all", Value::list(vec![]).to_bytes(), vec![], |_| {});
    carrier.ask("prompt", Value::list(vec![]).to_bytes(), vec![], |_| {});
    carrier.ask("picker", Value::list(vec![]).to_bytes(), vec![], |_| {});
    let lease3 = lease_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op3, _) = pr_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op3_p, _) = pk_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op3, op3_p);
    carrier.close();
    assert!(secrets_store.state.lock().unwrap().1.contains(&(op3, 0)));
    assert!(picker.state.lock().unwrap().1.contains(&(op3, 0)));
    assert_eq!(
        release_rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        lease3
    );
    let _ = AndroidLifeBackend.close_opening(op3);
}

#[test]
fn kotlin_android_host_services_timers_life_secrets_files_blocking_and_background() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Kotlin) {
        return;
    }
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("android/hybrid sits two levels under repository root");
    let app_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        app_dir.path().join("app.json"),
        r#"{
  "app": { "id": "dev.exact.test.kotlin.services", "name": "KotlinAndroidServices" },
  "grants": ["secret.keep token", "secret.keep sign_key", "secret.keep peer_key", "background.sync"],
  "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "bgWake" }]
}"#,
    )
    .unwrap();
    std::fs::write(
        app_dir.path().join("app.contract"),
        r#"component App:
  resource t = timersCheck() as shape string else empty()
  resource lr = lifeRefusesBgTask() as shape string else empty()
  resource ls = lifeStream() as shape string else empty()
  resource s = secretsCheck() as shape string else empty()
  resource f = filesCheck() as shape string else empty()
  resource b = bgCheck() as shape string else empty()
  resource w = bgWake() as shape string else empty()
  view:
    text t
"#,
    )
    .unwrap();
    std::fs::write(
        app_dir.path().join("app.kt"),
        r#"import exact.app.*
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

class KotlinAndroidServicesApp {
    suspend fun timersCheck(): String {
        val t0 = ExactInstant.now()
        sleepMs(10L)
        val elapsedOk = t0.elapsedMilliseconds() >= 7L
        val iv = intervalMs(5L)
        val tick1 = iv.next() != null
        val tick2 = iv.next() != null
        val timedOut = try {
            withTimeoutMs(5L) { sleepMs(5000L) }
            false
        } catch (_: ExactTimeoutException) {
            true
        }
        val fast = withTimeoutMs(5000L) { "fast" }
        val r1 = randomBytes(16)
        val r2 = randomBytes(16)
        return "$elapsedOk:${tick1 && tick2}:$timedOut:${fast == "fast"}:${!r1.contentEquals(r2)}"
    }

    suspend fun lifeRefusesBgTask(): String = try {
        Life.beginBackgroundTask("sync")
        "unexpected"
    } catch (e: ExactError) {
        "${e.code}:${e.message}"
    }

    suspend fun lifeStream(): String {
        val s1 = Life.events()
        val s2 = Life.events()
        return try {
            val a1 = s1.next()
            val a2 = s2.next()
            val b1 = s1.next()
            "${a1 == LifeEvent.Background && a2 == LifeEvent.Background}:${b1 == LifeEvent.MemoryWarning}:${Life.state() == LifeState.BACKGROUND}"
        } finally {
            s1.close()
            s2.close()
        }
    }

    suspend fun secretsCheck(): String {
        val big = ByteArray(80 * 1024) { 0x5A }
        val opts = Secrets.Options(
            accessible = Secrets.Accessible.WHEN_UNLOCKED_THIS_DEVICE_ONLY,
            unlock = Secrets.UnlockPolicy.NONE,
            prompt = "Confirm",
        )
        Secrets.write("token", big, opts)
        val read = Secrets.read("token", opts) ?: ByteArray(0)
        val k1 = Secrets.Keys.make("sign_key")
        val k2 = Secrets.Keys.make("peer_key")
        val sig = Secrets.Keys.sign("sign_key", "android-kotlin".encodeToByteArray())
        val s1 = Secrets.Keys.agree("sign_key", k2.publicKey)
        val s2 = Secrets.Keys.agree("peer_key", k1.publicKey)
        Secrets.Keys.delete("sign_key")
        val gone = Secrets.Keys.publicKey("sign_key") == null
        return "len=${read.size}:sig=${sig.isNotEmpty()}:ecdh=${s1.contentEquals(s2) && s1.size == 32}:gone=$gone"
    }

    suspend fun filesCheck(): String {
        val dirs = Files.dirs()
        val asset = Files.assetString("info.txt")
        // 6 concurrent blocking jobs prove the warm pool has no artificial thread cap.
        val latch = CountDownLatch(6)
        val tasks = (0 until 6).map {
            fork {
                blocking {
                    latch.countDown()
                    latch.await(3L, TimeUnit.SECONDS)
                }
            }
        }
        val par6 = tasks.awaitAll().all { it }
        val note = File(dirs.data, "kt-native.txt")
        blocking { note.writeText("from-kotlin") }
        val readBack = blocking { note.readText() }
        val watcher = Files.watch(dirs.data, recursive = false)
        val ping = File(dirs.data, "kt-ping.txt")
        blocking { ping.writeText("changed") }
        val watched = try {
            withTimeout(3.seconds) { watcher.next() != null }
        } catch (_: ExactTimeoutException) {
            false
        }
        watcher.close()
        val picked = Files.pick()
        val opened = Files.openPicked(picked[0].token, writable = false)
        val fdOk = opened.fd?.let { it >= 0 } ?: true
        opened.close()
        return "has_dirs=${File(dirs.data).exists()}:asset=$asset:io=$readBack:par6=$par6:watch=$watched:fd_ok=$fdOk"
    }

    suspend fun bgCheck(): String {
        val avail = Background.availability()
        val spec = Background.TaskSpec.refresh("bgWake", earliest = 30.seconds, requiresNetwork = true)
        Background.register("sync", spec)
        Background.request("sync", Background.RequestSpec.of(earliest = 100.milliseconds))
        Background.unregister("sync")
        return avail.lifetime
    }

    suspend fun bgWake(): String = "kotlin-workmanager-ran"
}

val exactApp = exactExport(
    ::KotlinAndroidServicesApp,
    "timersCheck", "lifeRefusesBgTask", "lifeStream", "secretsCheck", "filesCheck", "bgCheck", "bgWake",
)
"#,
    )
    .unwrap();

    let plan = contract::compile_path(&app_dir.path().join("app.contract")).unwrap();
    let plans = contract::app_code_plans(app_dir.path(), Some(&plan), None).unwrap();
    let built = exact_library_build::build_host_libraries(app_dir.path(), repo_root, Some(&plans))
        .unwrap()
        .remove(0);
    let entry = exact_library_session::load_dynamic_entry_named(
        &built.library,
        built.language.entry_symbol(),
    )
    .unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = tmp.path().join("assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("info.txt"), "android-kt-asset").unwrap();
    let folders = AppFolders {
        data: tmp.path().join("files"),
        caches: tmp.path().join("cache"),
        temp: tmp.path().join("cache/tmp"),
        shared: None,
        assets: Some(assets_dir.clone()),
    };

    let grants = "secret.keep token\nsecret.keep sign_key\nsecret.keep peer_key\nbackground.sync";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            Arc::new(AndroidTestSecrets::default()),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );
    let released = Arc::new(Mutex::new(Vec::new()));
    let seen_interval = Arc::new(Mutex::new(None));
    let seen_interval_c = seen_interval.clone();
    let bg_hooks = AndroidBackgroundHooks {
        register: Some(Arc::new(
            move |_id, _kind, _src, earliest_ms, _net, _pwr| {
                *seen_interval_c.lock().unwrap() = earliest_ms;
                Ok(())
            },
        )),
        ..AndroidBackgroundHooks::default()
    };

    let carrier = Carrier::start(entry.open().unwrap(), |replies| {
        compose_android_services(
            NoNetwork(replies.clone()),
            replies.clone(),
            Some((grants, bg_hooks)),
        )
        .with_secrets(NativeSecretBackend::new(granted))
        .with_files(NativeFileBackend::new(
            folders,
            Arc::new(DirAssetBackend::new(Some(assets_dir))),
            Arc::new(SafTestPicker(released.clone())),
            replies,
        ))
    });

    assert_eq!(ask(&carrier, "timersCheck"), "true:true:true:true:true");
    let refusal = ask(&carrier, "lifeRefusesBgTask");
    assert!(refusal.starts_with("E_UNSUPPORTED:"), "{refusal}");
    assert!(refusal.contains("JobScheduler"), "{refusal}");
    assert_eq!(
        ask(&carrier, "secretsCheck"),
        "len=81920:sig=true:ecdh=true:gone=true"
    );
    assert_eq!(
        ask(&carrier, "filesCheck"),
        "has_dirs=true:asset=android-kt-asset:io=from-kotlin:par6=true:watch=true:fd_ok=true"
    );
    assert_eq!(ask(&carrier, "bgCheck"), "system-relaunch");
    assert_eq!(*seen_interval.lock().unwrap(), Some(900_000));
    assert!(released.lock().unwrap().contains(&91));

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "lifeStream",
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );
    std::thread::sleep(Duration::from_millis(20));
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::BACKGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(bytes.bytes()).unwrap().as_str(),
        Some("true:true:true")
    );
    carrier.close();

    let entry2 = exact_library_session::load_dynamic_entry_named(
        &built.library,
        built.language.entry_symbol(),
    )
    .unwrap();
    let out = run_android_background_task(
        entry2.open().unwrap(),
        |replies| compose_android_services(NoNetwork(replies.clone()), replies, None),
        None,
        "bgWake",
        &[],
        Duration::from_secs(3),
        Some(BackgroundCancel::new()),
    )
    .unwrap();
    assert_eq!(
        Value::from_bytes(out.bytes()).unwrap().as_str(),
        Some("kotlin-workmanager-ran")
    );
}

#[test]
fn android_windowless_background_handler_has_services_budget_cancel_and_seeded_faults() {
    use std::sync::{Condvar, OnceLock};
    use std::time::Instant;

    static HANG_STARTED: OnceLock<Mutex<Option<Arc<(Mutex<bool>, Condvar)>>>> = OnceLock::new();
    static APP_DROPPED: OnceLock<Mutex<Option<Arc<(Mutex<bool>, Condvar)>>>> = OnceLock::new();

    #[derive(Default)]
    struct WindowlessAndroidApp;

    impl Drop for WindowlessAndroidApp {
        fn drop(&mut self) {
            if let Some(cell) = APP_DROPPED.get() {
                if let Some(gate) = cell.lock().unwrap().as_ref() {
                    *gate.0.lock().unwrap() = true;
                    gate.1.notify_all();
                }
            }
        }
    }

    impl exact_app::__private::App for WindowlessAndroidApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "bgSleep" => {
                        exact_app::sleep(Duration::from_millis(20)).await;
                        Ok(exact_app::__private::Value::Text("done".into()).into())
                    }
                    "bgSecretFile" => {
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
                    "bgHttp" => {
                        let reply = exact_app::http::get("https://api.example.test/sync")
                            .send()
                            .await?;
                        Ok(exact_app::__private::Value::Text(
                            String::from_utf8_lossy(&reply.body).into_owned(),
                        )
                        .into())
                    }
                    "bgHttpDenied" => {
                        let reply = exact_app::http::get("https://denied.example.test/sync")
                            .send()
                            .await?;
                        Ok(exact_app::__private::Value::Text(
                            String::from_utf8_lossy(&reply.body).into_owned(),
                        )
                        .into())
                    }
                    "bgHang" => {
                        if let Some(cell) = HANG_STARTED.get() {
                            if let Some(gate) = cell.lock().unwrap().as_ref() {
                                *gate.0.lock().unwrap() = true;
                                gate.1.notify_all();
                            }
                        }
                        std::future::pending::<()>().await;
                        unreachable!()
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    let table: &'static abi::Library = Box::leak(Box::new(exact_app::__private::library::<
        WindowlessAndroidApp,
    >(
        exact_app::__private::exports(&[
            "bgSleep",
            "bgSecretFile",
            "bgHttp",
            "bgHttpDenied",
            "bgHang",
        ]),
        &[],
    )));
    let make_lib = || unsafe { Library::new(table) }.unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("files");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("state.txt"), "android-file").unwrap();

    let secret_store = Arc::new(AndroidTestSecrets::default());
    secret_store
        .write("api.token", b"android-secret", &SecretOptions::default())
        .unwrap();
    let grants = "secret.keep api.token\nnet.fetch https://api.example.test";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            secret_store.clone(),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );

    let make_services = |granted: Arc<GrantedSecrets>, data: std::path::PathBuf| {
        let caches = tmp.path().join("cache");
        let temp = tmp.path().join("cache/tmp");
        move |replies: Replies| {
            let folders = AppFolders {
                data,
                caches,
                temp,
                shared: None,
                assets: None,
            };
            compose_android_services(NoNetwork(replies.clone()), replies.clone(), None)
                .with_secrets(NativeSecretBackend::new(granted))
                .with_files(NativeFileBackend::new(
                    folders,
                    Arc::new(DirAssetBackend::new(None)),
                    Arc::new(SafTestPicker(Arc::default())),
                    replies,
                ))
        }
    };

    // 1. Windowless handler sleeps 20 ms and answers.
    let t0 = Instant::now();
    let slept = run_android_background_task(
        make_lib(),
        make_services(granted.clone(), data.clone()),
        None,
        "bgSleep",
        &[],
        Duration::from_secs(3),
        None,
    )
    .unwrap();
    assert!(
        t0.elapsed() >= Duration::from_millis(15),
        "Android windowless handler must sleep 20 ms"
    );
    assert_eq!(
        Value::from_bytes(slept.bytes()).unwrap().as_str(),
        Some("done")
    );

    // 2. Windowless handler reads a stored secret and an app file.
    let sf = run_android_background_task(
        make_lib(),
        make_services(granted.clone(), data.clone()),
        None,
        "bgSecretFile",
        &[],
        Duration::from_secs(3),
        None,
    )
    .unwrap();
    assert_eq!(
        Value::from_bytes(sf.bytes()).unwrap().as_str(),
        Some("android-secret:android-file")
    );

    // 3. Windowless handler sends granted HTTP and refuses ungranted origin when HTTP is linked.
    #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
    {
        use exact_service_http::{AsyncHttpClient, HopEvent, HopRequest, OnHopEvent};

        struct StubHttp;
        impl AsyncHttpClient for StubHttp {
            fn start(&self, _: u64, _: HopRequest, on_event: OnHopEvent) {
                on_event(HopEvent::Head {
                    status: 200,
                    headers: Vec::new(),
                });
                on_event(HopEvent::Chunk {
                    bytes: b"android-http-ok".to_vec(),
                    done: true,
                });
            }
            fn read_next(&self, _: u64) {}
            fn push_body(&self, _: u64, _: Vec<u8>, _: bool) {}
            fn cancel(&self, _: u64) {}
        }

        let (make_http, _closes) = exact_library_session::network::Network::new(
            grants,
            Arc::new(|| Ok(Arc::new(StubHttp) as Arc<dyn AsyncHttpClient>)),
        )
        .unwrap();
        let http_ok = run_android_background_task(
            make_lib(),
            move |replies| {
                let base = make_http(replies.clone());
                compose_android_services(base, replies, None)
            },
            None,
            "bgHttp",
            &[],
            Duration::from_secs(3),
            None,
        )
        .unwrap();
        assert_eq!(
            Value::from_bytes(http_ok.bytes()).unwrap().as_str(),
            Some("android-http-ok")
        );

        let (make_http, _closes) = exact_library_session::network::Network::new(
            grants,
            Arc::new(|| Ok(Arc::new(StubHttp) as Arc<dyn AsyncHttpClient>)),
        )
        .unwrap();
        let http_denied = run_android_background_task(
            make_lib(),
            move |replies| {
                let base = make_http(replies.clone());
                compose_android_services(base, replies, None)
            },
            None,
            "bgHttpDenied",
            &[],
            Duration::from_secs(3),
            None,
        );
        assert!(
            http_denied.is_err(),
            "ungranted HTTP origin must be refused"
        );
    }

    // 4. Never-answering handler stops at budget AND at onStopJob cancellation, releasing thread.
    let dropped = Arc::new((Mutex::new(false), Condvar::new()));
    *APP_DROPPED.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(dropped.clone());
    let t0 = Instant::now();
    let timed_out = run_android_background_task(
        make_lib(),
        make_services(granted.clone(), data.clone()),
        None,
        "bgHang",
        &[],
        Duration::from_millis(40),
        None,
    );
    assert!(timed_out.is_err(), "Android handler must stop at budget");
    assert!(t0.elapsed() < Duration::from_secs(2));
    let guard = dropped.0.lock().unwrap();
    let (guard, _) = dropped
        .1
        .wait_timeout_while(guard, Duration::from_secs(2), |d| !*d)
        .unwrap();
    assert!(*guard, "Android carrier thread not released on budget stop");

    let dropped = Arc::new((Mutex::new(false), Condvar::new()));
    let started = Arc::new((Mutex::new(false), Condvar::new()));
    *APP_DROPPED.get().unwrap().lock().unwrap() = Some(dropped.clone());
    *HANG_STARTED
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(started.clone());
    let cancel = BackgroundCancel::new();
    let cancel_t = cancel.clone();
    let started_t = started.clone();
    let canceller = std::thread::spawn(move || {
        let g = started_t.0.lock().unwrap();
        let (g, _) = started_t
            .1
            .wait_timeout_while(g, Duration::from_secs(2), |s| !*s)
            .unwrap();
        assert!(*g, "Android hang handler never started");
        cancel_t.cancel();
    });
    let t0 = Instant::now();
    let cancelled = run_android_background_task(
        make_lib(),
        make_services(granted.clone(), data.clone()),
        None,
        "bgHang",
        &[],
        Duration::from_secs(10),
        Some(cancel),
    );
    canceller.join().unwrap();
    assert!(
        cancelled.is_err(),
        "Android handler must stop on onStopJob cancel"
    );
    assert!(t0.elapsed() < Duration::from_secs(2));
    let guard = dropped.0.lock().unwrap();
    let (guard, _) = dropped
        .1
        .wait_timeout_while(guard, Duration::from_secs(2), |d| !*d)
        .unwrap();
    assert!(*guard, "Android carrier thread not released on cancel");
    *APP_DROPPED.get().unwrap().lock().unwrap() = None;
    *HANG_STARTED.get().unwrap().lock().unwrap() = None;

    // 5. W1 seeded faults:
    // 5a. Running without services (NoNetwork only) fails both sleep and secret+file.
    assert!(
        run_android_background_task(
            make_lib(),
            NoNetwork,
            None,
            "bgSleep",
            &[],
            Duration::from_millis(60),
            None,
        )
        .is_err(),
        "seeded no-services fault: sleep without timers must fail"
    );
    assert!(
        run_android_background_task(
            make_lib(),
            NoNetwork,
            None,
            "bgSecretFile",
            &[],
            Duration::from_secs(2),
            None,
        )
        .is_err(),
        "seeded no-services fault: secret+file without services must fail"
    );
    // 5b. Seeded missing secret grant refuses secret read.
    let ungranted = Arc::new(
        GrantedSecrets::new(
            "",
            BTreeSet::new(),
            secret_store,
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );
    assert!(
        run_android_background_task(
            make_lib(),
            make_services(ungranted, data.clone()),
            None,
            "bgSecretFile",
            &[],
            Duration::from_secs(2),
            None,
        )
        .is_err(),
        "seeded missing secret.keep grant must fail"
    );
    // 5c. Seeded missing file fails file read.
    std::fs::remove_file(data.join("state.txt")).unwrap();
    assert!(
        run_android_background_task(
            make_lib(),
            make_services(granted, data),
            None,
            "bgSecretFile",
            &[],
            Duration::from_secs(2),
            None,
        )
        .is_err(),
        "seeded missing file must fail"
    );
}
