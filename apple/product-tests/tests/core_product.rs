//! Check the first scene, press and resize through both Apple session
//! constructors with the product's links (LLP 1190 C8, C10).
#![cfg(exact_core_product)]
use exact_apple_session::Session;
use exact_engine_api::*;
use exact_scene::text::{AxisOffer, Measurement, StyledPlatform};
use exact_scene::Snapshot;

/// A plain measurer whose answer depends on the size and the offered width: half the size
/// a character, broken into lines at the offer.
struct Measured;
impl Platform for Measured {
    fn measure(&self, text: &str, size: f32, width: f32) -> Metrics {
        let advance = size / 2.;
        let wrap = ((width / advance).floor() as usize).max(1);
        let n = text.chars().count();
        Metrics::new(
            (advance * n.min(wrap) as f32).min(width),
            size * n.max(1).div_ceil(wrap) as f32,
            size * 0.8,
        )
    }
}

fn viewport(width: f32) -> Viewport {
    Viewport {
        width,
        height: 844.,
        font: 17.,
    }
}

/// Hello's plan as the Apple tool compiles it for the product.
fn plan() -> Vec<u8> {
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    contract::compile_path_mapped(&source).unwrap().0.encode()
}

/// Each session has its own document generation. Compare the other rows
/// and the scene the host holds after applying them.
fn present<E: Engine>(e: &mut E, scene: &mut Snapshot, seen: &mut Vec<String>) -> Acknowledgement {
    let revision = e.take_revision().unwrap().expect("a revision");
    let h = revision.header;
    let mut rows = serde_json::to_value(&revision).unwrap();
    rows["header"]["generation"] = 0.into();
    seen.push(rows.to_string());
    scene.apply(&revision).unwrap();
    seen.push(format!("{:?}", scene.tables()));
    let receipt = Acknowledgement::new(h.session, h.revision, h.generation);
    seen.push(format!("acknowledge {:?}", e.acknowledge(receipt)));
    receipt
}

/// What a host sees of an opened engine: the first frame, a press on the root as the host
/// shows it, a narrow offer that breaks the label, and the first offer again.
fn script<E: Engine>(e: &mut E) -> Vec<String> {
    let (mut scene, mut seen) = (Snapshot::default(), vec![e.url()]);
    let shown = present(e, &mut scene, &mut seen);
    let root = scene.tables().roots[0];
    let press = Event::Shown {
        revision: shown.revision,
        generation: scene.item(root).unwrap().node.generation,
        input: Box::new(Event::Press { node: root }),
    };
    seen.push(format!("post {:?}", e.post(press)));
    seen.push(format!("run {:?}", e.run()));
    seen.push(format!(
        "after the press {:?}",
        e.take_revision().unwrap().is_none()
    ));
    for width in [60., 390.] {
        seen.push(format!("resize {:?}", e.resize(viewport(width))));
        present(e, &mut scene, &mut seen);
    }
    seen
}

/// The script on the core, through the session a core product's host creates.
fn on_core(measure: Box<dyn Platform>) -> Vec<String> {
    let mut session = Session::boot_core(&plan(), 1, viewport(390.), measure, true).unwrap();
    script(session.engine().unwrap())
}

#[test]
fn hello_on_the_core_presents_its_scene_and_resize() {
    let core = on_core(Box::new(Measured));
    // The first frame holds the label, the press reaches no handler, and the narrow offer
    // breaks the label into another scene.
    assert!(core[2].contains("Hello world"), "{}", core[2]);
    assert_eq!(
        core[4..7],
        ["post Queued", "run Dropped", "after the press true"]
    );
    assert_ne!(core[2], core[9], "the narrow offer's scene");
}

/// A session whose first open is its host's publishes nothing until that open, and then
/// presents what a session opened at creation presents.
#[test]
fn a_session_its_host_opens_presents_the_same_after_that_one_open() {
    let mut session =
        Session::boot_core(&plan(), 1, viewport(390.), Box::new(Measured), false).unwrap();
    let engine = session.engine().unwrap();
    assert!(matches!(engine.take_revision(), Ok(None)));
    assert_eq!(engine.open("/").unwrap(), "/");
    assert_eq!(script(engine), on_core(Box::new(Measured)));
}

/// A measurer that answers twice the advance, behind the session's plain measurer.
struct Wide;
impl Platform for Wide {
    fn measure(&self, text: &str, size: f32, width: f32) -> Metrics {
        Measured.measure(text, size * 2., width)
    }
}

struct StyledHello;

impl StyledPlatform for StyledHello {
    fn measure(&self, request: &Measurement<'_>) -> Metrics {
        let [run] = request.runs else {
            panic!("Hello has a single text run");
        };
        let width = match request.width {
            AxisOffer::Definite(width) => width,
            AxisOffer::MinContent => 0.,
            AxisOffer::MaxContent => f32::INFINITY,
        };
        Measured.measure(&run.text, run.style.font_size, width)
    }
}

#[test]
fn hello_plain_and_styled_sessions_agree_and_use_the_supplied_measurement() {
    let mut styled =
        Session::boot_core_styled(&plan(), 1, viewport(390.), Box::new(StyledHello), true).unwrap();
    let observed = script(styled.engine().unwrap());
    assert_eq!(on_core(Box::new(Measured)), observed);
    assert_ne!(on_core(Box::new(Wide))[1], observed[1]);
}

/// The stampable `dev-device` dynamic-core host (`exact_core_dynamic`, `StyleColumn::Ios`)
/// boots `apps/notes` (including queuing its HTTPS `allNotes` fetch through `URLSession`)
/// and `apps/apple-tabs` / `apps/product-tabs` cleanly without per-app link generation
/// (`LLP 1242` D2.2, `P11`).
#[cfg(exact_core_dynamic)]
#[test]
fn dev_device_dynamic_core_boots_admitted_apps_and_queues_https_fetches() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for app in ["hello", "notes", "apple-tabs", "product-tabs"] {
        let source = manifest_dir.join(format!("../../apps/{app}/app.contract"));
        let bytes = contract::compile_path_mapped(&source).unwrap().0.encode();
        let mut session =
            Session::boot_core(&bytes, 1, viewport(390.), Box::new(Measured), false).unwrap();
        let engine = session.engine().unwrap();
        // Mirror `App.swift` + `Applier.swift`: lend the live clock before the first `open`.
        assert_eq!(
            engine.engine.live_clock(Box::new(|| 1000.0)),
            Verdict::Accepted
        );
        assert_eq!(engine.open("/").unwrap(), "/");
        let rev = engine
            .take_revision()
            .unwrap()
            .expect("opening revision from dynamic core");
        let mut scene = Snapshot::default();
        scene.apply(&rev).unwrap();
        assert!(
            !scene.tables().roots.is_empty(),
            "{app} rendered empty root"
        );
        if app == "notes" {
            let work = engine.take_work();
            assert!(
                work.iter().any(|w| w.url == "https://notes.example/notes"),
                "notes must queue its HTTPS fetch on dev-device: {work:?}"
            );
        }
    }
}

#[cfg(not(exact_core_dynamic))]
#[test]
fn hello_refuses_unlinked_tables_before_sharing_the_plan() {
    use exact_apple_session::{exact_app_create, exact_app_destroy};
    let bytes = contract::compile(
        r#"type Page = { token: string? }
source feed(c: string?) -> Page:
  url "https://requests.example/feed"
component App:
  resource rows = feed(c) pages c: string next p => p.token limit 2
  view:
    text "Feed"
"#,
    )
    .unwrap()
    .encode();
    assert!(!exact_plan::Plan::decode(&bytes)
        .unwrap()
        .resource_pages
        .is_empty());
    for (plan, allowed) in [(plan(), true), (bytes, false)] {
        // SAFETY: The bytes live through creation and each handle is released once.
        let accepted = unsafe {
            let handle = exact_app_create(plan.as_ptr(), plan.len());
            exact_app_destroy(handle);
            !handle.is_null()
        };
        assert_eq!(accepted, allowed);
    }
}

/// The release core shows a table that compiled app code answers (LLP 1279 D4).
#[cfg(exact_app_library)]
#[test]
fn a_table_answer_is_shown() {
    let source = "type Trip = { name: string, km: number }\n\
        component App:\n\
        \x20 resource trips = trips() as shape Trip[] else empty()\n\
        \x20 view:\n\
        \x20   text `${trips.length} trips`\n";
    let plan = contract::compile(source).unwrap();
    let trips = plan
        .sources
        .iter()
        .find(|s| plan.str(s.name) == "trips")
        .unwrap();
    let layout = exact_slab::flat_list_layout(&plan, trips.ty).unwrap();
    let mut table = exact_slab::SlabWriter::new(&layout, 2).unwrap();
    for (row, (name, km)) in [("Harbor", 4.), ("Forest", 18.)].into_iter().enumerate() {
        table.begin_row(row);
        assert!(table.write_str_bytes(row, layout.cols[0].offset, name.as_bytes()));
        assert!(table.write_f64(row, layout.cols[1].offset, km));
    }
    let (words, total) = table.finish_words();
    let mut bytes: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
    bytes.truncate(total);

    let mut session =
        Session::boot_core(&plan.encode(), 1, viewport(390.), Box::new(Measured), true).unwrap();
    let engine = session.engine().unwrap();
    let mut scene = Snapshot::default();
    present(engine, &mut scene, &mut Vec::new());
    let calls = engine.engine.take_calls();
    let answer = Reply::CalledTable(SharedBytes::new(bytes));
    assert_eq!(
        engine.engine.deliver(&calls[0].capability, answer),
        Verdict::Accepted
    );
    present(engine, &mut scene, &mut Vec::new());
    let shown = format!("{:?}", scene.tables());
    assert!(shown.contains("2 trips"), "{shown}");
}

/// On the iOS/Apple release engine (`exact_core_product`) with Ibex's default 2,000 ms runaway
/// timeout, waiting on a compiled source, a compiled direct function (`exact:app`), a package
/// call, or a stream does not count toward TypeScript's 2-second limit, while a JS infinite loop
/// still trips it (LLP 1279 step 5c).
#[cfg(all(
    exact_app_library,
    exact_app_direct,
    exact_app_streams,
    feature = "app-modules",
    feature = "ibex-carrier"
))]
#[test]
fn release_core_ibex_two_second_limit_excludes_compiled_package_and_stream_waits() {
    use exact_apple_session::{
        app_modules::{exact_app_modules_reply, exact_app_modules_take},
        mac_calls::{
            exact_app_libraries_install, exact_mac_calls_close, exact_mac_calls_pump,
            exact_mac_calls_pump_frame, exact_mac_calls_start, exact_mac_calls_transfer,
        },
    };
    use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, DirectTrailer};
    use exact_library_session::{abi, AppLibraries};
    use exact_plan::{builder::PlanBuilder, TypeKind};
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    unsafe extern "C" fn slow_direct(_args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        std::thread::sleep(Duration::from_millis(2_200));
        out.cast::<f64>().write(42.0);
        0
    }

    fn slow_spec() -> DirectFunction {
        DirectFunction {
            name: "slowDirect".into(),
            params: vec![DirectParam::Number],
            ret: DirectReturn::Number,
        }
    }

    #[derive(Default)]
    struct ReleaseProbe;
    impl exact_app::__private::App for ReleaseProbe {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _args: Vec<exact_app::__private::Value>,
            _tables: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "slowCompiled" => exact_app::thread(|| {
                        std::thread::sleep(Duration::from_millis(2_200));
                        "compiled-ok".to_owned()
                    })
                    .await
                    .map(|s| {
                        exact_app::__private::Answer::Value(exact_app::__private::Value::Text(s))
                    }),
                    "slowStream" => {
                        let out = exact_app::Stream::<f64>::open_for_current_call();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(2_200));
                            let _ = out.try_send(99.0);
                            out.close();
                        });
                        Ok(exact_app::__private::Answer::StreamDone)
                    }
                    other => Err(exact_app::Error::code("E_UNKNOWN", other)),
                }
            })
        }
    }

    extern "C" fn release_entry(_: *const abi::Platform) -> *const abi::Library {
        let digest = slow_spec().digest();
        // A session asks once, and its app code stays loaded.
        Box::leak(Box::new(exact_app::__private::library::<ReleaseProbe>(
            exact_app::__private::exports_with_functions(
                &["slowCompiled", "slowStream"],
                &[("slowDirect", digest.as_str())],
            ),
            &[exact_app::__private::Function(slow_direct as *const c_void)],
        )))
    }

    let contract_src = r#"component App:
  resource fromCompiled = slowCompiled() as shape string else empty()
  resource fromDirect = callDirect() as shape number else empty()
  resource fromPkg = callPkg() as shape string else empty()
  resource fromStream = slowStream() as shape number else empty()
  mutation spin as shape number
  derive spinErr = match failure(spin) { case some(f) => f.message, case none => "" }
  action doSpin:
    send spin = spinForever()
  view:
    column:
      text `${fromCompiled}|${fromDirect}|${fromPkg}|${fromStream}|${spinErr}`
      button "Spin" press=doSpin
"#;
    let mut builder = PlanBuilder::from_plan(contract::compile(contract_src).unwrap());
    let str_ty = builder.primitive(TypeKind::String);
    let slow_pkg = builder.source("slowPkg", &[], str_ty);
    builder.module(
        slow_pkg,
        ("probe", "local/probe"),
        "slowPkg",
        true,
        false,
        "",
        "",
        "",
    );
    let plan = builder.finish().unwrap().encode();

    let ts_src = r#"import { slowDirect } from "exact:app";
let finish;
function slowPkg() {
  __exact_turn_host("local/probe#slowPkg", "{}");
  return new Promise(resolve => { finish = resolve; });
}
function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "");
  if (!reply) return false;
  finish(JSON.parse(reply.slice(reply.indexOf(":+") + 2)));
  return true;
}
function callDirect() { return slowDirect(1); }
async function callPkg() { return await slowPkg(); }
function spinForever() { for (;;) {} }
export { __exactLocalPump, callDirect, callPkg, spinForever };"#;
    let range = ts_src.rfind("export {").unwrap()..ts_src.len();
    let bindings = vec![
        ("__exactLocalPump".to_owned(), "__exactLocalPump".to_owned()),
        ("callDirect".to_owned(), "callDirect".to_owned()),
        ("callPkg".to_owned(), "callPkg".to_owned()),
        ("spinForever".to_owned(), "spinForever".to_owned()),
    ];
    let input = exact_js_ibex_compile::BundleInput::admit(ts_src, range.clone(), &bindings)
        .unwrap()
        .with_direct_app();
    let trailer = DirectTrailer {
        tables: Vec::new(),
        functions: vec![slow_spec()],
    };
    let ibc = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_direct_trailer(&trailer)
        .bytes;

    let mut session =
        Session::boot_core(&plan, 1, viewport(390.), Box::new(Measured), true).unwrap();
    let (wake_tx, wake_rx) = mpsc::channel::<bool>();
    type Signal = mpsc::Sender<bool>;
    unsafe extern "C" fn wake_cb(ctx: *mut c_void, refused: bool) {
        let _ = (&*ctx.cast::<Signal>()).send(refused);
    }
    unsafe extern "C" fn release_cb(ctx: *mut c_void) {
        drop(Box::from_raw(ctx.cast::<Signal>()));
    }
    let worker = unsafe {
        exact_mac_calls_start(
            plan.as_ptr(),
            plan.len(),
            ibc.as_ptr(),
            ibc.len(),
            null_mut(),
            Box::into_raw(Box::new(wake_tx)).cast(),
            wake_cb,
            release_cb,
        )
    };
    assert!(!worker.is_null());
    static ENTRIES: [abi::Entry; 1] = [release_entry];
    let app_libs = AppLibraries::linked(&ENTRIES, "");
    assert!(unsafe { exact_app_libraries_install(worker, &app_libs) });

    let session_ptr = (&raw mut session).cast::<c_void>();
    assert!(unsafe { exact_mac_calls_pump(worker, session_ptr) });

    // Acknowledge opening revision so updates flow.
    let mut scene = Snapshot::default();
    let ack_if_ready = |s: &mut Session, sc: &mut Snapshot| {
        let eng = s.engine().unwrap();
        if let Some(rev) = eng.take_revision().unwrap() {
            let h = rev.header;
            sc.apply(&rev).unwrap();
            let _ = eng.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation));
        }
    };
    ack_if_ready(&mut session, &mut scene);

    // Wait for `local/probe.slowPkg` request from `app.ts`, hold it for 2,200 ms (> 2s Ibex limit),
    // then reply and confirm all 4 (>2s) results land cleanly.
    let mut pkg_id: Option<u64> = None;
    let mut pkg_reply_at: Option<Instant> = None;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let _ = wake_rx.recv_timeout(Duration::from_millis(40));
        unsafe {
            let _ = exact_mac_calls_transfer(worker, session_ptr);
            let _ = exact_mac_calls_pump_frame(worker, session_ptr);
        }
        if pkg_id.is_none() {
            let mut started = Vec::<u64>::new();
            unsafe extern "C" fn on_start(
                ctx: *mut c_void,
                id: u64,
                _: u64,
                _: u64,
                _: u64,
                _: bool,
                _: u32,
                _: u32,
                _: *const u8,
                _: usize,
                _: *const u8,
                _: usize,
            ) {
                (&mut *ctx.cast::<Vec<u64>>()).push(id);
            }
            unsafe extern "C" fn on_cancel(_: *mut c_void, _: u64) {}
            unsafe {
                exact_app_modules_take(
                    session_ptr,
                    (&raw mut started).cast(),
                    false,
                    on_start,
                    on_cancel,
                );
            }
            if let Some(id) = started.into_iter().next() {
                pkg_id = Some(id);
                pkg_reply_at = Some(Instant::now() + Duration::from_millis(2_200));
            }
        }
        if let (Some(id), Some(at)) = (pkg_id, pkg_reply_at) {
            if Instant::now() >= at {
                let body = b"\"pkg-ok\"";
                unsafe {
                    let _ =
                        exact_app_modules_reply(session_ptr, id, true, body.as_ptr(), body.len());
                }
                pkg_reply_at = None;
            }
        }
        ack_if_ready(&mut session, &mut scene);
        let text = format!("{:?}", scene.tables());
        if text.contains("compiled-ok|42|pkg-ok|99|") {
            break;
        }
    }
    let shown = format!("{:?}", scene.tables());
    assert!(
        shown.contains("compiled-ok|42|pkg-ok|99|"),
        "all 2.2s waits (compiled source, exact:app direct, package call, stream) must succeed on release core without hitting Ibex 2s timeout; saw: {shown}"
    );

    // Control: pure JS infinite loop MUST still trip the 2-second Ibex runaway timeout.
    let btn = scene
        .tables()
        .items
        .iter()
        .find(|i| i.node.kind == exact_scene::Kind::Button as u32)
        .expect("spin button")
        .node;
    let press = Event::Shown {
        revision: scene.header.revision,
        generation: btn.generation,
        input: Box::new(Event::Press { node: btn.node }),
    };
    let eng = session.engine().unwrap();
    let post_verdict = eng.post(press);
    let run_verdict = eng.run();
    unsafe extern "C" fn noop_start(
        _: *mut c_void,
        _: u64,
        _: u64,
        _: u64,
        _: u64,
        _: bool,
        _: u32,
        _: u32,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
    ) {
    }
    unsafe extern "C" fn noop_cancel(_: *mut c_void, _: u64) {}
    unsafe {
        // Move `spinForever()` from `engine.take_calls()` into `modules.ordinary`.
        exact_app_modules_take(session_ptr, null_mut(), false, noop_start, noop_cancel);
    }
    assert!(unsafe { exact_mac_calls_pump(worker, session_ptr) });
    let spin_deadline = Instant::now() + Duration::from_secs(6);
    let mut tripped = false;
    while Instant::now() < spin_deadline {
        let _ = wake_rx.recv_timeout(Duration::from_millis(50));
        unsafe {
            exact_app_modules_take(session_ptr, null_mut(), false, noop_start, noop_cancel);
        }
        assert!(unsafe { exact_mac_calls_pump(worker, session_ptr) });
        ack_if_ready(&mut session, &mut scene);
        let text = format!("{:?}", scene.tables());
        if !text.contains("compiled-ok|42|pkg-ok|99|\"")
            && text.contains("compiled-ok|42|pkg-ok|99|")
        {
            tripped = true;
            break;
        }
    }
    let final_shown = format!("{:?}", scene.tables());
    unsafe { exact_mac_calls_close(worker) };
    assert!(
        tripped,
        "control pure JS infinite loop must still trip Ibex 2s runaway timeout on release core (post={post_verdict:?}, run={run_verdict:?}); saw: {final_shown}"
    );
}

#[cfg(all(feature = "ibex-carrier", exact_core_dynamic))]
#[test]
fn app_worker_opens_after_the_window_releases_the_only_plan_bytes() {
    use exact_apple_session::{exact_app_create, exact_app_destroy, mac_calls::*};
    use std::{ffi::c_void, ptr, sync::mpsc, time::Duration};

    type Signal = mpsc::Sender<bool>;
    unsafe extern "C" fn notify(ctx: *mut c_void, refused: bool) {
        let _ = (*ctx.cast::<Signal>()).send(refused);
    }
    unsafe extern "C" fn release(ctx: *mut c_void) {
        drop(Box::from_raw(ctx.cast::<Signal>()));
    }

    unsafe extern "C" fn measure(_: *const u8, len: usize, size: f32, _: f32, out: *mut Metrics) {
        *out = Metrics::new(len as f32 * size, size, size * 0.8);
    }
    let bytes = contract::compile(
        r#"component Notes
  state body = "hi"
  resource out = formatNote(body) as shape string else empty()
  view
    text out
"#,
    )
    .unwrap()
    .encode();
    let code = exact_js_ibex_compile::compile_module(
        "app.ts",
        "export function formatNote(body: string): string { return body; }",
    )
    .unwrap()
    .bytes;
    let (sender, receiver) = mpsc::channel::<bool>();
    unsafe {
        assert!(exact_app_create(bytes.as_ptr(), 8).is_null());
        let app = exact_app_create(bytes.as_ptr(), bytes.len());
        assert!(!app.is_null());
        drop(bytes);
        let (engine, _) = exact_apple_session::build_core_in_app(
            app,
            1,
            true,
            false,
            viewport(390.),
            Some(measure),
            ptr::null(),
            0,
            ptr::null_mut(),
            None,
            None,
        )
        .unwrap();
        let mut session = Session::prepared::<true>(engine).unwrap();
        let worker = exact_mac_calls_start_in_app(
            app,
            ptr::null(),
            0,
            code.as_ptr(),
            code.len(),
            ptr::null(),
            Box::into_raw(Box::new(sender)).cast(),
            notify,
            release,
        );
        exact_app_destroy(app);
        assert!(!worker.is_null());
        let raw = (&mut session as *mut Session).cast();
        assert!(exact_mac_calls_pump(worker, raw));
        assert!(!receiver.recv_timeout(Duration::from_secs(10)).unwrap());
        assert!(exact_mac_calls_pump(worker, raw));
        exact_mac_calls_close(worker);
        let mut scene = Snapshot::default();
        scene.apply(&session.take().unwrap()).unwrap();
        assert!(scene
            .tables()
            .sides
            .texts
            .values()
            .any(|(_, text)| text == "hi"));
    }
}

#[cfg(all(exact_app_library, not(exact_mac_store)))]
#[test]
fn library_worker_keeps_the_window_plan_without_source_bytes() {
    use exact_apple_session::{exact_app_create, exact_app_destroy, mac_calls::*, retain_app};
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
        sync::Arc,
    };
    unsafe extern "C" fn notify(_: *mut c_void, _: bool) {}
    unsafe extern "C" fn release(_: *mut c_void) {}
    let bytes = contract::compile("component App:\n  view:\n    text \"hi\"\n")
        .unwrap()
        .encode();
    unsafe {
        let app = exact_app_create(bytes.as_ptr(), bytes.len());
        assert!(!app.is_null());
        let plan = Arc::downgrade(retain_app(app).unwrap().plan());
        let raw = exact_mac_calls_start_in_app(
            app,
            null(),
            0,
            null(),
            0,
            null(),
            null_mut(),
            notify,
            release,
        );
        exact_app_destroy(app);
        assert!(!raw.is_null());
        let kept = plan.upgrade();
        exact_mac_calls_close(raw);
        assert!(kept.is_some());
    }
}
