//! Shared suite harness and direct-vs-Exact helpers used by both Linux and Windows Step 5d
//! desktop service integration tests (LLP 1279 step 5d).

use super::exact_linux::{
    app_code::{AppCode, AppIdentity},
    app_code_services::{
        service_files::{AppFolders, DirAssetBackend, FileChange, HostFileService, PickedBackend},
        DesktopServiceConfig,
    },
    host::Host,
    Calls,
};
use exact_library_build::{build_shared, Host as BuildHost, Language};
use exact_plan::{Plan, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn encode_args(args: Vec<Value>) -> Vec<u8> {
    Value::list(args).to_bytes()
}

pub fn value_text(v: Value) -> String {
    v.text().to_owned()
}

pub struct BuiltSuiteApp {
    _dir: tempfile::TempDir,
    pub lib_path: PathBuf,
    pub plan: Plan,
    pub app_id: String,
}

// Linux arm64 has a Kotlin/Native target but no host compiler.
fn cross_built_kotlin() -> Option<PathBuf> {
    if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        std::env::var_os("EXACT_KN_SUITE_DIR").map(PathBuf::from)
    } else {
        None
    }
}

pub fn suite_languages() -> Vec<Language> {
    use Language as L;
    let langs = [
        L::Rust,
        L::C,
        L::Cpp,
        L::Zig,
        L::Laser,
        L::Blood,
        L::Alien,
        L::Swift,
    ];
    let mut langs: Vec<_> = langs
        .into_iter()
        .filter(|l| cfg!(target_os = "linux") || !matches!(l, L::Laser | L::Alien))
        .filter(|&l| exact_library_build::test_compiler(l))
        .collect();
    if cross_built_kotlin().is_some() {
        langs.push(L::Kotlin);
    } else {
        match exact_library_build::check_kotlin_native_tools(&[]) {
            Ok(()) => langs.push(L::Kotlin),
            Err(why) if std::env::var("EXACT_REQUIRE_ALL_LANGS").as_deref() == Ok("1") => {
                panic!("{why}")
            }
            Err(why) => eprintln!("without app.kt: {why}"),
        }
    }
    langs
}

pub fn build_suite_row(row: &str, lang: Language, host: BuildHost, release: bool) -> BuiltSuiteApp {
    let src = workspace_root().join("app-library/suite").join(row);
    let tmp = tempfile::tempdir().expect("suite temp dir");
    let (app_dir, work_dir) = (tmp.path().join("app"), tmp.path().join("work"));
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    let target_name = host.id();
    let code_file = lang.file_name();
    for f in ["app.contract", "app.json", code_file] {
        fs::copy(src.join(f), app_dir.join(f)).unwrap();
    }
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(app_dir.join("app.json")).unwrap()).unwrap();
    let app_id = manifest["app"]["id"]
        .as_str()
        .unwrap_or("dev.exact.suite")
        .to_owned();
    let contract::PortCompiled::Ordinary(plan, _) = contract::CompileSession::new()
        .compile_path_ported_for_target(&app_dir.join("app.contract"), target_name)
        .expect("compile suite contract")
    else {
        panic!("expected ordinary plan for {row}");
    };
    let plans = contract::app_code_plans(&app_dir, Some(&plan), Some(target_name)).unwrap();
    let lib_path = work_dir.join(exact_library_build::library_file(host));
    if let Some(dir) = cross_built_kotlin().filter(|_| lang == Language::Kotlin) {
        fs::copy(
            dir.join(row).join(exact_library_build::library_file(host)),
            &lib_path,
        )
        .unwrap();
    } else {
        build_shared(
            &app_dir,
            &workspace_root(),
            &work_dir.join("build"),
            host,
            exact_toolchain_api::TARGET,
            &manifest,
            Some(&plans),
            release,
            &lib_path,
        )
        .unwrap_or_else(|e| panic!("build_shared {row}/{code_file} failed: {e}"));
    }
    BuiltSuiteApp {
        _dir: tmp,
        lib_path,
        plan,
        app_id,
    }
}

pub fn open_suite_app(built: &BuiltSuiteApp, exe_path: Option<PathBuf>) -> AppCode {
    let mut cfg = DesktopServiceConfig::new(AppIdentity::new(built.app_id.clone(), false));
    if let Some(exe) = exe_path {
        cfg = cfg.with_exe(exe);
    }
    AppCode::open_file(&built.lib_path, None, &built.plan, false, cfg)
        .unwrap_or_else(|e| panic!("open {} failed: {e}", built.app_id))
}

pub fn call_text(app: &mut AppCode, source: &str, args: Vec<Value>) -> String {
    value_text(
        app.run_source_blocking(source, &encode_args(args), Duration::from_secs(20))
            .unwrap_or_else(|e| panic!("{source} failed: {e}")),
    )
}

pub fn median_us(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

pub fn p95_us(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    let idx = ((samples.len() as f64) * 0.95).floor() as usize;
    samples[idx.min(samples.len() - 1)]
}

pub fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let dl = Instant::now() + Duration::from_secs(5);
    while !cond() {
        assert!(Instant::now() < dl, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(15));
    }
}

pub fn wait_for_watch_hit(changes: &Mutex<Vec<FileChange>>, suffix: &str) {
    wait_until(&format!("watch event {suffix}"), || {
        changes
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.path.ends_with(suffix))
    });
}

pub fn verify_watch_dirs(
    folders: AppFolders,
    picker: Arc<dyn PickedBackend>,
    dirs: &[PathBuf],
    recursive: bool,
    ping_file: &Path,
) {
    let changes = Arc::new(Mutex::new(Vec::<FileChange>::new()));
    let cb = changes.clone();
    let svc = HostFileService::new(
        folders,
        Arc::new(DirAssetBackend::new(None)),
        picker,
        move |ev| cb.lock().unwrap().push(ev),
    );
    for d in dirs {
        svc.watch(d, recursive).unwrap();
    }
    fs::write(ping_file, b"ping").unwrap();
    wait_for_watch_hit(&changes, ping_file.file_name().unwrap().to_str().unwrap());
    svc.unwatch_all();
}

pub fn verify_timers_row(built: &BuiltSuiteApp) {
    let mut app = open_suite_app(built, None);
    assert_eq!(
        call_text(&mut app, "waitFor", vec![Value::Number(25.0)]),
        "slept:25"
    );
    assert_eq!(call_text(&mut app, "raceTimeout", vec![]), "timed-out");
    assert_eq!(call_text(&mut app, "checkClock", vec![]), "clock-ok");
}

pub fn verify_life_focus(app: &mut AppCode) {
    assert_eq!(call_text(app, "lifeStatus", vec![]), "foreground");
    app.window_active(false);
    assert_eq!(call_text(app, "lifeStatus", vec![]), "background");
    app.window_active(true);
    assert_eq!(call_text(app, "lifeStatus", vec![]), "foreground");
    assert_eq!(call_text(app, "probeBgTask", vec![]), "life-ok");
    let headless = app.run_headless("lifeStatus").unwrap();
    assert_eq!(headless, Value::from("background"));
    app.window_active(true);
}

pub fn verify_secrets_roundtrip(built: &BuiltSuiteApp, has_tpm: bool, after_save: impl FnOnce()) {
    let mut app = open_suite_app(built, None);
    let _ = call_text(&mut app, "secretOp", vec![Value::from("delete")]);
    for (op, want) in [("read", "missing"), ("save", "saved")] {
        assert_eq!(call_text(&mut app, "secretOp", vec![Value::from(op)]), want);
    }
    drop(app);

    let mut app2 = open_suite_app(built, None);
    assert_eq!(
        call_text(&mut app2, "secretOp", vec![Value::from("read")]),
        "after-reload"
    );
    after_save();
    for (op, want) in [
        ("big", "big:73728"),
        ("denied", "denied"),
        ("delete", "deleted"),
        ("read", "missing"),
    ] {
        assert_eq!(
            call_text(&mut app2, "secretOp", vec![Value::from(op)]),
            want
        );
    }
    let keys_res = app2.run_source_blocking(
        "secretOp",
        &encode_args(vec![Value::from("keys")]),
        Duration::from_secs(20),
    );
    if has_tpm {
        assert_eq!(value_text(keys_res.expect("TPM keys")), "keys-ok");
    } else {
        assert!(keys_res.unwrap_err().contains("E_UNSUPPORTED"));
    }
}

pub fn verify_files_row(built: &BuiltSuiteApp, expected_written: Option<&Path>) {
    let mut app = open_suite_app(built, None);
    let _ = call_text(&mut app, "fileOp", vec![Value::from("remove")]);
    for (op, want) in [("read", "missing"), ("write", "wrote")] {
        assert_eq!(call_text(&mut app, "fileOp", vec![Value::from(op)]), want);
    }
    if let Some(p) = expected_written {
        assert_eq!(fs::read_to_string(p).unwrap(), "from-files");
    }
    for (op, want) in [
        ("read", "from-files"),
        ("list", "hello.txt"),
        ("remove", "removed"),
        ("read", "missing"),
    ] {
        assert_eq!(call_text(&mut app, "fileOp", vec![Value::from(op)]), want);
    }
}

pub fn verify_b6_bg_frame_latency(tag: &str, built: &BuiltSuiteApp, exe: PathBuf) {
    let mut host = Host::boot(
        built.plan.clone(),
        "/",
        open_suite_app(built, Some(exe)),
        (),
        (640, 480),
    )
    .unwrap();
    let press_id = |h: &mut Host<AppCode, ()>, id: &str| {
        let node = h.find(id).unwrap_or_else(|| panic!("missing testId {id}"));
        h.press(node).unwrap();
        h.settle().unwrap();
        let _ = h.frame().unwrap();
    };
    let wait_for =
        |h: &mut Host<AppCode, ()>, what: &str, check: &dyn Fn(&Host<AppCode, ()>) -> bool| {
            let dl = Instant::now() + Duration::from_secs(15);
            while !check(h) {
                assert!(Instant::now() < dl, "{what} never completed");
                h.settle().unwrap();
                let _ = h.frame().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        };
    let t0 = Instant::now();
    press_id(&mut host, "schedule");
    let frame_us = t0.elapsed().as_secs_f64() * 1e6;

    let t1 = Instant::now();
    press_id(&mut host, "check");
    wait_for(&mut host, "sibling readWork", &|h| {
        h.text("status").as_deref() != Some("none")
    });
    let sibling_us = t1.elapsed().as_secs_f64() * 1e6;
    wait_for(&mut host, "scheduleWork", &|h| {
        h.text("sched")
            .as_deref()
            .is_some_and(|s| s.starts_with("scheduled:"))
    });
    press_id(&mut host, "cancel-btn");
    wait_for(&mut host, "cancelWork", &|h| {
        h.text("cancel").as_deref() == Some("cancelled")
    });
    println!("[{tag}] b6_frame_during_bg_register press_frame={frame_us:.1}us sibling_read={sibling_us:.1}us");
    assert!(
        frame_us < 16_000.0,
        "UI frame blocked during bg register: {frame_us:.1}us"
    );
}

pub fn verify_bg_row(
    built: &BuiltSuiteApp,
    exe: PathBuf,
    check_after_schedule: impl FnOnce(),
    check_empty: impl Fn(),
) {
    let mut app = open_suite_app(built, Some(exe.clone()));
    assert_eq!(call_text(&mut app, "readWork", vec![]), "pending");
    assert!(call_text(&mut app, "scheduleWork", vec![]).starts_with("scheduled:"));
    check_after_schedule();
    let mut headless = open_suite_app(built, Some(exe));
    assert_eq!(call_text(&mut headless, "bgTick", vec![]), "done");
    assert_eq!(call_text(&mut app, "readWork", vec![]), "bg-done");
    assert_eq!(call_text(&mut app, "cancelWork", vec![]), "cancelled");
    check_empty();
    let _ = call_text(&mut app, "scheduleWork", vec![]);
    assert!(
        super::exact_linux::app_code_services::clean_background_schedules(&built.app_id, false)
            .unwrap()
            >= 1
    );
    check_empty();
}

pub fn bench_pair(
    tag: &str,
    name: &str,
    n: usize,
    mut direct: impl FnMut(),
    mut exact: impl FnMut(),
) {
    let (mut d_us, mut e_us) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for _ in 0..n {
        let t0 = Instant::now();
        direct();
        d_us.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    for _ in 0..n {
        let t0 = Instant::now();
        exact();
        e_us.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    let (d, e) = (median_us(&mut d_us), median_us(&mut e_us));
    println!(
        "[{tag}] {name} direct_med={d:.1}us exact_med={e:.1}us ratio={:.2}x",
        e / d.max(0.1)
    );
}

pub fn bench_files_common(tag: &str, folders: AppFolders, picker: Arc<dyn PickedBackend>) {
    let direct_path = folders.data.join("direct-bench.bin");
    let svc = HostFileService::new(
        folders,
        Arc::new(DirAssetBackend::new(None)),
        picker,
        |_: FileChange| {},
    );
    let data = vec![b'F'; 4096];
    bench_pair(
        tag,
        "files_4kb_wr",
        100,
        || {
            fs::write(&direct_path, &data).unwrap();
            assert_eq!(fs::read(&direct_path).unwrap().len(), data.len());
        },
        || {
            svc.private_write("exact-bench.bin", &data).unwrap();
            assert_eq!(
                svc.private_read("exact-bench.bin").unwrap().unwrap().len(),
                data.len()
            );
        },
    );
    let _ = fs::remove_file(&direct_path);
    let _ = svc.private_remove("exact-bench.bin");
}
