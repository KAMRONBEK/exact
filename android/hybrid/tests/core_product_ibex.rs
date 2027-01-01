//! Android release engine (`exact_core_product`) proof that waiting on a compiled source, a
//! compiled direct function (`exact:app`), a package call, or a stream does not count toward
//! Ibex's 2-second TypeScript runaway limit, while a pure JS infinite loop still trips it
//! (LLP 1279 step 5c).
#![cfg(all(
    exact_core_product,
    exact_local_calls,
    exact_app_library,
    exact_app_direct,
    exact_app_streams,
    feature = "app-modules",
    feature = "ibex-carrier"
))]

use exact_android::app_library::{abi, AppLibraries};
use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, DirectTrailer};
use exact_plan::{builder::PlanBuilder, TypeKind, Value};
use std::ffi::c_void;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

mod wire;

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
                .map(|s| exact_app::__private::Answer::Value(exact_app::__private::Value::Text(s))),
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
    static LIB: OnceLock<abi::Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let digest = slow_spec().digest();
        exact_app::__private::library::<ReleaseProbe>(
            exact_app::__private::exports_with_functions(
                &["slowCompiled", "slowStream"],
                &[("slowDirect", digest.as_str())],
            ),
            &[exact_app::__private::Function(slow_direct as *const c_void)],
        )
    })
}

fn parse_first_call_id(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 12 {
        return None;
    }
    let id = i64::from_le_bytes(bytes[4..12].try_into().ok()?);
    (id > 0).then_some(id as u64)
}

#[test]
fn android_release_core_ibex_two_second_limit_excludes_compiled_package_and_stream_waits() {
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
      button "Spin" press=doSpin testId="spin"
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

    let mut session = Session::boot_with_kept_and_ibc(
        &plan,
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        None,
        Some(ibc),
    )
    .unwrap();
    let (tx, wakes) = mpsc::channel::<()>();
    let tx = Mutex::new(tx);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = tx.lock().unwrap().send(());
    });
    static ENTRIES: [abi::Entry; 1] = [release_entry];
    let app = AppLibraries::linked(&ENTRIES, "");
    unsafe {
        session
            .install_app_libraries(&app, &abi::Platform::NONE, wake, 0)
            .unwrap();
    }
    let mut mirror = wire::Mirror::default();
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }

    let mut pkg_id = parse_first_call_id(&session.take_local_calls());
    let mut pkg_reply_at = pkg_id.map(|_| Instant::now() + Duration::from_millis(2_200));
    let mut now_ms = 1u64;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let _ = wakes.recv_timeout(Duration::from_millis(40));
        now_ms += 40;
        let _ = session.wake_app_libraries_frame(now_ms);
        if pkg_id.is_none() {
            if let Some(id) = parse_first_call_id(&session.take_local_calls()) {
                pkg_id = Some(id);
                pkg_reply_at = Some(Instant::now() + Duration::from_millis(2_200));
            }
        }
        if let (Some(id), Some(at)) = (pkg_id, pkg_reply_at) {
            if Instant::now() >= at {
                assert!(session.complete_local_call(
                    id,
                    Some(Value::str("pkg-ok").to_bytes()),
                    now_ms,
                ));
                pkg_reply_at = None;
            }
        }
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        let texts = mirror.texts_under(mirror.roots[0]);
        if texts.iter().any(|t| t == "compiled-ok|42|pkg-ok|99|") {
            break;
        }
    }
    let texts = mirror.texts_under(mirror.roots[0]);
    assert!(
        texts.iter().any(|t| t == "compiled-ok|42|pkg-ok|99|"),
        "all 2.2s waits (compiled source, exact:app direct, package call, stream) must succeed on Android release core without hitting Ibex 2s timeout; saw: {texts:?}"
    );

    // Control: pure JS infinite loop MUST still trip the 2-second Ibex runaway timeout.
    let node = mirror.by_test_id("spin").expect("spin button");
    let gen = mirror.nodes[&node].generation;
    assert!(session.press(mirror.revision, node, gen, now_ms + 1));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    let texts = mirror.texts_under(mirror.roots[0]);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("compiled-ok|42|pkg-ok|99|") && t != "compiled-ok|42|pkg-ok|99|"),
        "control pure JS infinite loop must still trip Ibex 2s runaway timeout on Android release core; saw: {texts:?}"
    );
}

#[test]
fn android_admits_popover_toggle_without_swipe_actions() {
    assert!(!exact_core_plan::SWIPE_TOGGLES);
    let plan = contract::compile(
        r#"component App:
  state shown = false
  action changed(e: ToggleEvent):
    shown = e.newState == "open"
  view:
    column:
      button "Open" popovertarget="panel"
      column id="panel" popover="auto" toggle=changed:
        text "Panel"
"#,
    )
    .unwrap();
    let report = exact_core_link::DYNAMIC
        .admit_on(
            exact_core_plan::AdmissionHost::AndroidCanvas,
            &plan,
            |_, _| {},
        )
        .unwrap();
    assert!(report.missing.is_empty(), "{:?}", report.missing);
}
