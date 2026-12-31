//! Linux integration tests and direct-vs-Exact benchmarks for the five compiled app-code
//! services (`timers`, `life`, `secrets`, `files`, `background`) in Rust and C (LLP 1279 step 5d).
#![cfg(target_os = "linux")]

#[path = "desktop_services/common.rs"]
mod common;
#[path = "desktop_services/dbus_mock.rs"]
mod dbus_mock;
use ::exact_linux;

use common::{
    bench_files_common, bench_pair, build_suite_row, call_text, encode_args, median_us,
    open_suite_app, p95_us, verify_b6_bg_frame_latency, verify_bg_row, verify_files_row,
    verify_life_focus, verify_secrets_roundtrip, verify_timers_row, verify_watch_dirs, wait_until,
    BuiltSuiteApp,
};
use dbus_mock::{dir_contains_bytes, PrivateDbusMock};
use exact_library_build::Host as BuildHost;
use exact_linux::{
    app_code_services::{
        linux_background, linux_files, linux_secrets, linux_tpm,
        service_files::{PickRequest, PickedBackend},
        service_secrets::native::{
            HardwareKeyStore, KeyOptions, NativeSecretStore, SecretOptions, UnlockPolicy,
        },
        service_timers::OsTimerScheduler,
    },
    Calls,
};
use exact_plan::Value;
use std::{
    ffi::{c_int, c_void, OsString},
    fs,
    os::unix::ffi::OsStringExt,
    path::PathBuf,
    ptr,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}
#[repr(C)]
struct Itimerspec {
    it_interval: Timespec,
    it_value: Timespec,
}

unsafe extern "C" {
    fn timerfd_create(clockid: c_int, flags: c_int) -> c_int;
    fn timerfd_settime(
        fd: c_int,
        flags: c_int,
        new_v: *const Itimerspec,
        old_v: *mut Itimerspec,
    ) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
}

fn bench_linux_timers() {
    let fd = unsafe { timerfd_create(1, 0o2000000) };
    assert!(fd >= 0);
    let (tx, rx) = mpsc::channel::<(u64, Instant)>();
    let sched = OsTimerScheduler::new(move |id| {
        let _ = tx.send((id, Instant::now()));
    });
    for delay_ms in [1u64, 5, 10] {
        let delay = Duration::from_millis(delay_ms);
        let spec = Itimerspec {
            it_interval: Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: Timespec {
                tv_sec: 0,
                tv_nsec: (delay_ms as i64) * 1_000_000,
            },
        };
        let arm_read = || {
            assert_eq!(unsafe { timerfd_settime(fd, 0, &spec, ptr::null_mut()) }, 0);
            let mut exp = 0u64;
            assert_eq!(unsafe { read(fd, (&raw mut exp).cast(), 8) }, 8);
        };
        for w in 0..3u64 {
            arm_read();
            sched.set(w + 1, delay);
            let _ = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        let (mut d_over, mut e_over, mut delta_v) = (
            Vec::with_capacity(20),
            Vec::with_capacity(20),
            Vec::with_capacity(20),
        );
        for i in 0..20u64 {
            let t0 = Instant::now();
            if i % 2 == 0 {
                assert_eq!(unsafe { timerfd_settime(fd, 0, &spec, ptr::null_mut()) }, 0);
                sched.set(100 + i, delay);
            } else {
                sched.set(100 + i, delay);
                assert_eq!(unsafe { timerfd_settime(fd, 0, &spec, ptr::null_mut()) }, 0);
            }
            let mut exp = 0u64;
            assert_eq!(unsafe { read(fd, (&raw mut exp).cast(), 8) }, 8);
            let t_direct = t0.elapsed();
            let (fired, fired_at) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(fired, 100 + i);
            let d_us = t_direct.saturating_sub(delay).as_secs_f64() * 1e6;
            let e_us = fired_at
                .saturating_duration_since(t0)
                .saturating_sub(delay)
                .as_secs_f64()
                * 1e6;
            d_over.push(d_us);
            e_over.push(e_us);
            delta_v.push(e_us - d_us);
        }
        let (dm, dp, em, ep, delta) = (
            median_us(&mut d_over),
            p95_us(&mut d_over),
            median_us(&mut e_over),
            p95_us(&mut e_over),
            median_us(&mut delta_v),
        );
        let min_d = delta_v.first().copied().unwrap_or(delta);
        println!("[LINUX_BENCH] timers_{delay_ms}ms direct_overshoot_med={dm:.1}us (p95={dp:.1}us) exact_overshoot_med={em:.1}us (p95={ep:.1}us) paired_delta_med={delta:+.1}us paired_delta_min={min_d:+.1}us");
        assert!(
            min_d <= 100.0,
            "timer overhead exceeded 100us: min={min_d:.1}us"
        );
    }
    unsafe { close(fd) };
}

fn bench_linux_life(bus_addr: &str, life_built: &BuiltSuiteApp) {
    use gio::{
        glib::{prelude::*, variant::Handle},
        prelude::*,
    };
    let mut app = open_suite_app(life_built, None);
    let _ = call_text(&mut app, "probeBgTask", vec![]);
    bench_pair(
        "LINUX_BENCH",
        "life_inhibit",
        20,
        || {
            let conn = gio::DBusConnection::for_address_sync(
                bus_addr,
                gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                    | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
                None,
                gio::Cancellable::NONE,
            )
            .unwrap();
            let (rep, fds) = conn
                .call_with_unix_fd_list_sync(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                    "Inhibit",
                    Some(&("sleep", "bench", "bench", "delay").to_variant()),
                    None,
                    gio::DBusCallFlags::NONE,
                    2_000,
                    gio::UnixFDList::NONE,
                    gio::Cancellable::NONE,
                )
                .unwrap();
            let (Handle(idx),) = rep.get::<(Handle,)>().unwrap();
            drop(fds.unwrap().get(idx).unwrap());
            let _ = conn.close_sync(gio::Cancellable::NONE);
        },
        || assert_eq!(call_text(&mut app, "probeBgTask", vec![]), "life-ok"),
    );
}

fn bench_linux_secrets() {
    use gio::prelude::*;
    use libsecret::{
        prelude::*, Collection, CollectionFlags, Item, ItemCreateFlags, Schema,
        SchemaAttributeType, SchemaFlags, Service, ServiceFlags, Value as SecValue,
    };
    let store = linux_secrets::LinuxSecretServiceStore::new("dev.exact.bench.sec".into(), false);
    let (opts, payload) = (SecretOptions::default(), vec![b'S'; 1024]);
    store.write("bench", &payload, &opts).unwrap();
    let _ = (
        store.read("bench", &opts).unwrap(),
        store.delete("bench", &opts).unwrap(),
    );

    let svc = Service::open_sync(
        Service::static_type(),
        None,
        ServiceFlags::OPEN_SESSION,
        gio::Cancellable::NONE,
    )
    .unwrap();
    let col = Collection::for_alias_sync(
        Some(&svc),
        "default",
        CollectionFlags::NONE,
        gio::Cancellable::NONE,
    )
    .unwrap()
    .unwrap();
    let schema = Schema::new(
        "org.exact3.AppSecret",
        SchemaFlags::NONE,
        std::collections::HashMap::from(
            ["application", "name"].map(|k| (k, SchemaAttributeType::String)),
        ),
    );
    let payload_str = std::str::from_utf8(&payload).unwrap();
    bench_pair(
        "LINUX_BENCH",
        "secrets_1kb_wrd",
        20,
        || {
            let sv = SecValue::new(payload_str, "application/octet-stream");
            let item = Item::create_sync(
                &col,
                Some(&schema),
                std::collections::HashMap::from([
                    ("application", "dev.exact.bench.direct"),
                    ("name", "bench"),
                ]),
                "bench",
                &sv,
                ItemCreateFlags::REPLACE,
                gio::Cancellable::NONE,
            )
            .unwrap();
            item.load_secret_sync(gio::Cancellable::NONE).unwrap();
            item.delete_sync(gio::Cancellable::NONE).unwrap();
        },
        || {
            store.write("bench", &payload, &opts).unwrap();
            assert_eq!(
                store.read("bench", &opts).unwrap().unwrap().len(),
                payload.len()
            );
            store.delete("bench", &opts).unwrap();
        },
    );
}

fn bench_linux_background(bg_built: &BuiltSuiteApp) {
    let (dir, _) = linux_background::systemd_user_dir().unwrap();
    fs::create_dir_all(&dir).unwrap();
    let (svc_p, tmr_p) = (
        dir.join("direct-bench.service"),
        dir.join("direct-bench.timer"),
    );
    let mut app = open_suite_app(bg_built, Some(PathBuf::from("/usr/bin/true")));
    let _ = (
        call_text(&mut app, "scheduleWork", vec![]),
        call_text(&mut app, "cancelWork", vec![]),
    );
    bench_pair(
        "LINUX_BENCH",
        "bg_systemd_reg_unreg",
        50,
        || {
            fs::write(
                &svc_p,
                "[Unit]\nDescription=bench\n[Service]\nType=oneshot\nExecStart=/bin/true\n",
            )
            .unwrap();
            fs::write(&tmr_p, "[Unit]\nDescription=bench\n[Timer]\nOnActiveSec=5s\n[Install]\nWantedBy=timers.target\n").unwrap();
            fs::remove_file(&tmr_p).unwrap();
            fs::remove_file(&svc_p).unwrap();
        },
        || {
            assert!(call_text(&mut app, "scheduleWork", vec![]).starts_with("scheduled:"));
            assert_eq!(call_text(&mut app, "cancelWork", vec![]), "cancelled");
        },
    );
}

#[test]
fn linux_five_services_rust_c_and_benchmarks() {
    let release = cfg!(not(debug_assertions));
    let mode = if release { "release" } else { "debug" };
    println!("[LINUX_SERVICES] mode={mode}");

    let mock = PrivateDbusMock::start();
    let xdg_root = tempfile::tempdir().unwrap();
    let (data_home, cache_home, runtime_dir, systemd_dir) = (
        xdg_root.path().join("data"),
        xdg_root.path().join("cache"),
        xdg_root.path().join("runtime"),
        xdg_root.path().join("systemd-user"),
    );
    for d in [&data_home, &cache_home, &runtime_dir, &systemd_dir] {
        fs::create_dir_all(d).unwrap();
    }
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &mock.address);
        std::env::set_var("EXACT_LINUX_LOGIND_BUS", &mock.address);
        std::env::set_var("EXACT_LINUX_PORTAL_BUS", &mock.address);
        std::env::set_var("XDG_DATA_HOME", &data_home);
        std::env::set_var("XDG_CACHE_HOME", &cache_home);
        std::env::set_var("XDG_RUNTIME_DIR", &runtime_dir);
        std::env::set_var("EXACT_SYSTEMD_USER_DIR", &systemd_dir);
    }

    assert!(linux_secrets::probe_secret_service()
        .unwrap_err()
        .contains("org.freedesktop.secrets"));
    let secrets_rs = build_suite_row("secrets", "rust", BuildHost::Linux, "linux", release);
    {
        let mut app = open_suite_app(&secrets_rs, None);
        let err = app
            .run_source_blocking(
                "secretOp",
                &encode_args(vec![Value::from("save")]),
                Duration::from_secs(10),
            )
            .unwrap_err();
        assert!(
            err.contains("org.freedesktop.secrets")
                && dir_contains_bytes(xdg_root.path(), b"after-reload").is_none()
        );
    }

    mock.enable_secret_service();
    linux_secrets::probe_secret_service().unwrap();
    linux_files::probe_desktop_portal().unwrap();
    {
        let (prod, dev, def) = (
            linux_secrets::LinuxSecretServiceStore::new("dev.exact.b11.sec".into(), false),
            linux_secrets::LinuxSecretServiceStore::new("dev.exact.b11.sec".into(), true),
            SecretOptions::default(),
        );
        assert_eq!(
            prod.write(
                "tok",
                b"v",
                &SecretOptions {
                    unlock: UnlockPolicy::UserPresence,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .code,
            "E_UNSUPPORTED"
        );
        prod.write("iso", b"prod-val", &def).unwrap();
        dev.write("iso", b"dev-val", &def).unwrap();
        assert_eq!(
            (
                prod.read("iso", &def).unwrap().as_deref(),
                dev.read("iso", &def).unwrap().as_deref()
            ),
            (Some(&b"prod-val"[..]), Some(&b"dev-val"[..]))
        );

        mock.state().collection_locked = true;
        let before = mock.state().unlock_calls;
        let locked = linux_secrets::LinuxSecretServiceStore::new("dev.exact.b11.sec".into(), false);
        assert_eq!(
            locked.read("iso", &def).unwrap().as_deref(),
            Some(&b"prod-val"[..])
        );
        assert!(mock.state().unlock_calls > before);

        {
            let mut s = mock.state();
            (s.collection_locked, s.unlock_blocks) = (true, true);
        }
        let cs = Arc::new(linux_secrets::LinuxSecretServiceStore::new(
            "dev.exact.b11.cancel".into(),
            false,
        ));
        let (cw, (tx, rx)) = (cs.clone(), mpsc::channel());
        let t = std::thread::spawn(move || {
            let _ = tx.send(cw.read(
                "iso",
                &SecretOptions {
                    scope: (77, 9),
                    ..Default::default()
                },
            ));
        });
        std::thread::sleep(Duration::from_millis(80));
        cs.cancel_request(77, 9);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap_err()
                .code,
            "E_CANCELLED"
        );
        t.join().unwrap();
        let before = {
            let mut s = mock.state();
            s.unlock_dismissed = true;
            s.unlock_calls
        };
        assert_eq!(cs.read("iso", &def).unwrap_err().code, "E_CANCELLED");
        assert_eq!(mock.state().unlock_calls, before + 1, "asked once");
        {
            let mut s = mock.state();
            (s.unlock_blocks, s.unlock_dismissed, s.collection_locked) = (false, false, false);
        }
        prod.delete("iso", &def).unwrap();
        dev.delete("iso", &def).unwrap();
    }

    let (mut rust_life_built, mut rust_bg_built) = (None, None);
    let mut langs = vec!["rust", "c"];
    match exact_library_build::find_alien(&[]) {
        Ok(_) => langs.push("alien"),
        Err(why) if std::env::var("EXACT_REQUIRE_ALL_LANGS").as_deref() == Ok("1") => {
            panic!("{why}")
        }
        Err(why) => eprintln!("without app.aln: {why}"),
    }
    for lang in langs {
        verify_timers_row(&build_suite_row(
            "timers",
            lang,
            BuildHost::Linux,
            "linux",
            release,
        ));

        let life = build_suite_row("life", lang, BuildHost::Linux, "linux", release);
        {
            let mut app = open_suite_app(&life, None);
            let before = mock.state().inhibit_count;
            verify_life_focus(&mut app);
            assert!(mock.state().inhibit_count > before && mock.all_inhibitors_released());
            for (sleep, want) in [(true, "background"), (false, "foreground")] {
                mock.emit_prepare_for_sleep(sleep);
                wait_until(want, || call_text(&mut app, "lifeStatus", vec![]) == want);
            }
            app.window_active(false);
            assert_eq!(call_text(&mut app, "lifeStatus", vec![]), "background");
            mock.emit_prepare_for_sleep(true);
            std::thread::sleep(Duration::from_millis(50));
            mock.emit_prepare_for_sleep(false);
            std::thread::sleep(Duration::from_millis(80));
            assert_eq!(call_text(&mut app, "lifeStatus", vec![]), "background");
            app.window_active(true);
            assert_eq!(call_text(&mut app, "lifeStatus", vec![]), "foreground");
        }
        if lang == "rust" {
            rust_life_built = Some(life);
        }

        let secrets_c;
        let secrets = if lang == "rust" {
            &secrets_rs
        } else {
            secrets_c = build_suite_row("secrets", lang, BuildHost::Linux, "linux", release);
            &secrets_c
        };
        verify_secrets_roundtrip(secrets, linux_tpm::probe_tpm().is_ok(), || {
            assert_eq!(dir_contains_bytes(xdg_root.path(), b"after-reload"), None);
        });
        verify_files_row(
            &build_suite_row("files", lang, BuildHost::Linux, "linux", release),
            Some(&data_home.join("exact/apps/dev.exact.suite.files/private/notes/hello.txt")),
        );

        let bg = build_suite_row("background", lang, BuildHost::Linux, "linux", release);
        let _ = fs::remove_file(
            data_home.join("exact/apps/dev.exact.suite.background/private/bg-status.txt"),
        );
        let base =
            linux_background::systemd_unit_base("dev.exact.suite.background", false, "sync", false);
        let (svc_u, tmr_u) = (
            systemd_dir.join(format!("{base}.service")),
            systemd_dir.join(format!("{base}.timer")),
        );
        verify_bg_row(
            &bg,
            PathBuf::from("/usr/local/bin/exact-suite-bg"),
            || {
                let (svc_t, tmr_t) = (
                    fs::read_to_string(&svc_u).unwrap(),
                    fs::read_to_string(&tmr_u).unwrap(),
                );
                assert!(
                    svc_t.contains("--background \"bgTick\"")
                        && svc_t
                            .contains("ConditionFileIsExecutable=/usr/local/bin/exact-suite-bg")
                        && svc_t.contains("--require-network")
                        && !svc_t.contains("After=network-online.target")
                        && !tmr_t.contains("Persistent=true")
                );
            },
            || assert!(!svc_u.exists() && !tmr_u.exists()),
        );
        if lang == "rust" {
            rust_bg_built = Some(bg);
        }
        println!("[LINUX_SUITE] lang={lang} mode={mode} timers=ok life=ok secrets=ok files=ok background=ok");
    }

    {
        let ext = tempfile::tempdir().unwrap();
        let picked = ext.path().join("picked-doc.txt");
        fs::write(&picked, "portal-persisted-content").unwrap();
        {
            let mut s = mock.state();
            (s.portal_paths, s.portal_cancel) = (vec![picked.clone()], false);
        }
        let app_data = data_home.join("exact/apps/dev.exact.portal.test");
        fs::create_dir_all(&app_data).unwrap();
        let picker1 = linux_files::LinuxPortalPicker::new("dev.exact.portal.test".into())
            .with_bus_override(Some(mock.address.clone()))
            .with_parent_window_override("x11:1234abcd".into());
        let items = picker1
            .pick(&PickRequest {
                is_dir: false,
                multiple: false,
                writable: true,
                persist: true,
                types: vec!["txt".into()],
            })
            .unwrap();
        {
            let s = mock.state();
            assert_eq!(
                (
                    items.len(),
                    items[0].path.as_deref(),
                    s.last_portal_parent.as_str(),
                    s.last_doc_add_flags & 8
                ),
                (1, Some(picked.as_path()), "x11:1234abcd", 0)
            );
            assert!(!app_data.join("portal-grants.json").exists() && !s.docs.is_empty());
        }
        let bookmark = items[0].bookmark.clone();

        mock.state().portal_paths = vec![ext.path().to_path_buf()];
        assert!(
            picker1
                .pick(&PickRequest {
                    is_dir: true,
                    multiple: false,
                    writable: true,
                    persist: true,
                    types: vec![]
                })
                .unwrap()[0]
                .is_dir
        );
        assert_eq!(mock.state().last_doc_add_flags & 8, 8);

        let non_utf8 = ext
            .path()
            .join(OsString::from_vec(b"nonutf8-\xFF\xFE.bin".to_vec()));
        fs::write(&non_utf8, b"raw-bytes-ok").unwrap();
        mock.state().portal_paths = vec![non_utf8];
        let nu = picker1.pick(&PickRequest::default()).unwrap();
        let re_nu = picker1.open_picked(&nu[0].bookmark, false).unwrap();
        assert_eq!(fs::read(re_nu.path.unwrap()).unwrap(), b"raw-bytes-ok");
        picker1.release_picked(re_nu.lease_id);

        mock.state().portal_blocks = true;
        let before_close = mock.state().portal_close_count;
        let pa = Arc::new(
            linux_files::LinuxPortalPicker::new("dev.exact.portal.cancel".into())
                .with_bus_override(Some(mock.address.clone())),
        );
        let (pw, (tx, rx)) = (pa.clone(), mpsc::channel());
        let t = std::thread::spawn(move || {
            let _ = tx.send(pw.pick_for(99, 7, &PickRequest::default()));
        });
        std::thread::sleep(Duration::from_millis(80));
        pa.cancel_pick(99, 7);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap_err()
                .code,
            "E_CANCELLED"
        );
        t.join().unwrap();
        assert!(mock.state().portal_close_count > before_close);
        mock.state().portal_blocks = false;
        drop(picker1);

        let picker2 = linux_files::LinuxPortalPicker::new("dev.exact.portal.test".into())
            .with_bus_override(Some(mock.address.clone()));
        let reopened = picker2.open_picked(&bookmark, true).unwrap();
        assert_eq!(
            fs::read_to_string(reopened.path.unwrap()).unwrap(),
            "portal-persisted-content"
        );
        picker2.release_picked(reopened.lease_id);

        let folders = linux_files::xdg_app_folders("dev.exact.inotify.test", false, None);
        let root = folders.data.join("many-dirs");
        let dirs: Vec<PathBuf> = (0..150)
            .map(|i| {
                let d = root.join(format!("d{i:03}"));
                fs::create_dir_all(&d).unwrap();
                d
            })
            .collect();
        verify_watch_dirs(
            folders,
            Arc::new(picker2),
            &dirs,
            false,
            &root.join("d149/ping.txt"),
        );
        println!("[LINUX_PORTAL_INOTIFY] portal_bookmark_relaunch=ok inotify_150_dirs=ok");
    }

    if linux_tpm::probe_tpm().is_err() {
        let tpm = linux_tpm::LinuxTpmKeyStore::new(
            "dev.exact.tpm.probe".into(),
            data_home.join("tpm-probe"),
        );
        assert_eq!(
            tpm.make("k1", &KeyOptions::default()).unwrap_err().code,
            "E_UNSUPPORTED"
        );
    }

    verify_b6_bg_frame_latency(
        "LINUX_BENCH",
        rust_bg_built.as_ref().unwrap(),
        PathBuf::from("/bin/true"),
    );
    bench_linux_timers();
    bench_linux_life(&mock.address, rust_life_built.as_ref().unwrap());
    bench_linux_secrets();
    let bf = linux_files::xdg_app_folders("dev.exact.bench.files", false, None);
    let bp = Arc::new(linux_files::LinuxPortalPicker::new(
        "dev.exact.bench.files".into(),
    ));
    bench_files_common("LINUX_BENCH", bf, bp);
    bench_linux_background(rust_bg_built.as_ref().unwrap());
}
