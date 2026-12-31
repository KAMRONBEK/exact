//! Windowless headless background run test for compiled Alien (`app.aln`) libraries
//! through `exact_library_session::background::run_background_task` (and Apple's unified
//! `exact_library_background_run` when compiled with Apple background features) without any
//! UI scene or JavaScript engine (LLP 1266.003, LLP 1279 step 6c).

use exact_library_build::{
    codegen::ContractPlans, host_target, test_compiler, CrateType, Language, Package,
};
use exact_library_session::{
    abi,
    background::{run_background_task, BackgroundCancel},
    services::{NativeFileBackend, OsTimerBackend, ServiceBundle},
    Failure, Library, NoNetwork,
};
use exact_plan::Value;
use exact_service_files::{AppFolders, DirAssetBackend, UnsupportedPicker};
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("apple crate sits directly under repository root")
        .to_path_buf()
}

struct LoadedAlienLib {
    entry: abi::Entry,
}

impl LoadedAlienLib {
    fn open(path: &Path) -> Self {
        let c_path = CString::new(path.to_str().expect("utf8 dylib path")).unwrap();
        // Keep the loaded library mapped for the process lifetime, matching
        // `exact_library_session`: cancelled/timed-out `run_background_task` detaches its
        // carrier thread without joining, so unmapping via `dlclose` would race thread teardown.
        let handle = unsafe {
            libc::dlopen(
                c_path.as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NODELETE,
            )
        };
        assert!(!handle.is_null(), "dlopen failed for {}", path.display());
        let sym = CString::new("exact_library_alien").unwrap();
        let ptr = unsafe { libc::dlsym(handle, sym.as_ptr()) };
        assert!(!ptr.is_null(), "missing exact_library_alien symbol");
        let entry: abi::Entry = unsafe { std::mem::transmute(ptr) };
        Self { entry }
    }

    fn library(&self) -> Library {
        let plat = abi::Platform {
            java_vm: std::ptr::null_mut(),
            class_loader: std::ptr::null_mut(),
        };
        let raw = unsafe { (self.entry)(&plat) };
        assert!(!raw.is_null(), "exact_library_alien returned null");
        unsafe { Library::new(raw) }.expect("valid Alien exact_library")
    }
}

fn build_alien_bg_dylib(dir: &Path) -> (PathBuf, exact_plan::Plan) {
    let plan = contract::compile(
        r#"component App:
  mutation synced as shape string
  mutation bumped as shape string
  mutation slept as shape string
  mutation fileOut as shape string
  mutation hung as shape string
  action a1:
    send synced = syncFeed()
  action a2:
    send bumped = bumpActivity("act-1", "done", "ok")
  action a3:
    send slept = syncSleep()
  action a4:
    send fileOut = syncFile()
  action a5:
    send hung = syncHang()
  view:
    column:
      button "Sync" press=a1
"#,
    )
    .unwrap();
    let plans = ContractPlans::from_plan(plan.clone());

    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alienbg","name":"AlienBg"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.aln"),
        r#"(import exact_app)

(def exact-sources () -> str "syncFeed, bumpActivity, syncSleep, syncFile, syncHang")

(def sync-feed () -> Task
  (task-ok "done"))

(def bump-activity ((a str) (n str) (v str)) -> Task
  (task-ok (cat a ":" n ":" v)))

(def sync-sleep () -> Task
  (task-do
    (sleep 20)
    (task-ok "slept")))

(def sync-file () -> Task
  (task-do
    (wrep <- (file-private-write "note.txt" "from-alien-bg"))
    (if (not (SvcReply-ok wrep))
      (task-fail (SvcReply-code wrep) (SvcReply-message wrep))
      (task-do
        (rep <- (file-private-read "note.txt"))
        (if (and (SvcReply-ok rep) (SvcReply-has-data rep))
          (task-ok (SvcReply-data rep))
          (task-fail (SvcReply-code rep) (SvcReply-message rep)))))))

(def sync-hang () -> Task
  (task-on-drop
    (file-private-write "dropped.txt" "cleaned")
    (task-do
      (sleep 30000)
      (task-ok "never"))))
"#,
    )
    .unwrap();

    let work = dir.join("work");
    let target = host_target();
    let built = Package {
        app: &app,
        root: &repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Alien, false)
    .expect("compile Alien background dylib");
    (built.library, plan)
}

#[test]
fn alien_windowless_background_run_supports_args_timers_files_and_cancel() {
    if !test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (dylib_path, plan) = build_alien_bg_dylib(dir.path());
    let loaded = LoadedAlienLib::open(&dylib_path);

    let data_dir = dir.path().join("data");
    let caches_dir = dir.path().join("caches");
    let temp_dir = dir.path().join("temp");
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(&caches_dir).unwrap();
    fs::create_dir_all(&temp_dir).unwrap();
    fs::write(data_dir.join("note.txt"), "from-alien-bg").unwrap();

    let make_folders = || AppFolders {
        data: data_dir.clone(),
        caches: caches_dir.clone(),
        temp: temp_dir.clone(),
        shared: None,
        assets: None,
    };

    // 1. Plain background refresh handler (no window, no JS engine).
    let ans = run_background_task(
        loaded.library(),
        |r| ServiceBundle::new(NoNetwork(r.clone()), r),
        Some(&plan),
        "syncFeed",
        &[],
        Duration::from_secs(5),
        None,
    )
    .expect("syncFeed must succeed");
    assert_eq!(Value::from_bytes(ans.bytes()).unwrap(), Value::from("done"));

    // 2. Live Activity 3-argument press handler.
    let press_args = Value::list(vec![
        Value::from("act-1"),
        Value::from("done"),
        Value::from("ok"),
    ])
    .to_bytes();
    let ans = run_background_task(
        loaded.library(),
        |r| ServiceBundle::new(NoNetwork(r.clone()), r),
        Some(&plan),
        "bumpActivity",
        &press_args,
        Duration::from_secs(5),
        None,
    )
    .expect("bumpActivity must succeed");
    assert_eq!(
        Value::from_bytes(ans.bytes()).unwrap(),
        Value::from("act-1:done:ok")
    );

    // 3. Real OS timer sleep inside windowless run.
    let t0 = Instant::now();
    let ans = run_background_task(
        loaded.library(),
        |r| ServiceBundle::new(NoNetwork(r.clone()), r.clone()).with_timers(OsTimerBackend::new(r)),
        Some(&plan),
        "syncSleep",
        &[],
        Duration::from_secs(5),
        None,
    )
    .expect("syncSleep must succeed");
    assert!(
        t0.elapsed() >= Duration::from_millis(15),
        "syncSleep must actually wait on OS timer"
    );
    assert_eq!(
        Value::from_bytes(ans.bytes()).unwrap(),
        Value::from("slept")
    );

    // 4. Real NativeFileBackend private storage read inside windowless run.
    let folders = make_folders();
    let ans = run_background_task(
        loaded.library(),
        |r| {
            ServiceBundle::new(NoNetwork(r.clone()), r.clone()).with_files(NativeFileBackend::new(
                folders,
                Arc::new(DirAssetBackend::new(None)),
                Arc::new(UnsupportedPicker::new("unsupported")),
                r,
            ))
        },
        Some(&plan),
        "syncFile",
        &[],
        Duration::from_secs(5),
        None,
    )
    .expect("syncFile must succeed");
    assert_eq!(
        Value::from_bytes(ans.bytes()).unwrap(),
        Value::from("from-alien-bg")
    );

    // 5. External OS expiration cancellation stops a waiting Alien task promptly.
    let cancel = BackgroundCancel::new();
    let cancel_trigger = cancel.clone();
    let trigger = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        cancel_trigger.cancel();
    });
    let folders = make_folders();
    let begun = Instant::now();
    let res = run_background_task(
        loaded.library(),
        |r| {
            ServiceBundle::new(NoNetwork(r.clone()), r.clone())
                .with_timers(OsTimerBackend::new(r.clone()))
                .with_files(NativeFileBackend::new(
                    folders,
                    Arc::new(DirAssetBackend::new(None)),
                    Arc::new(UnsupportedPicker::new("unsupported")),
                    r,
                ))
        },
        Some(&plan),
        "syncHang",
        &[],
        Duration::from_secs(10),
        Some(cancel),
    );
    trigger.join().unwrap();
    assert!(
        matches!(res, Err(Failure::Unavailable(_))),
        "cancelled syncHang must return Unavailable"
    );
    assert!(
        begun.elapsed() < Duration::from_secs(2),
        "cancelled syncHang must stop promptly, took {:?}",
        begun.elapsed()
    );

    // 6. Time-budget expiration stops a waiting Alien task promptly.
    let begun = Instant::now();
    let res = run_background_task(
        loaded.library(),
        |r| ServiceBundle::new(NoNetwork(r.clone()), r.clone()).with_timers(OsTimerBackend::new(r)),
        Some(&plan),
        "syncHang",
        &[],
        Duration::from_millis(60),
        None,
    );
    assert!(matches!(res, Err(Failure::Unavailable(_))));
    assert!(begun.elapsed() < Duration::from_secs(2));
}
