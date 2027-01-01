//! Contract and JVM behavioral regression tests for Android hybrid HTTP transport & settlement:
//! 1. Cancelling an in-flight HTTP request retires its pending count once across both orderings
//!    (cancel before completion, and completion already queued when abort arrives) so
//!    `reportFullyDrawn()` is never pinned pending.
//! 2. Routine HTTP failure logs carry only the request ID and bounded failure category — never
//!    the request URL or raw exception text.
//! 3. `HttpTransport.execute` publishes a per-request active slot before invoking the backend so
//!    inline completion, cancel-before-handle-install, and completion-during-cancel leave zero
//!    leaked entries.

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use std::path::PathBuf;

fn hybrid_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn wire_failure_numbers_keep_their_meaning() {
    use exact_engine_api::FailureKind;
    for (code, expected) in [
        (0, FailureKind::Network),
        (1, FailureKind::Refused),
        (2, FailureKind::Timeout),
        (3, FailureKind::Decode),
        (4, FailureKind::Unsent),
        (5, FailureKind::Network),
        (u32::MAX, FailureKind::Network),
    ] {
        assert_eq!(
            exact_android::failure_kind_from_wire(code),
            expected,
            "{code}"
        );
    }
}

#[test]
fn activity_wires_launch_workers_and_platform_exit_before_content_attachment() {
    // The JVM has no Activity or window manager. Check only their wiring here.
    // SplashExitTest drives frame commits, handoff and teardown.
    let activity = include_str!("../app/src/main/java/exact/android/ExactActivity.kt");
    let (before_create, create) = activity.split_once("override fun onCreate(").unwrap();
    let (setup, _) = create.split_once("setContentView(").unwrap();
    let (early, _) = setup.split_once("themeState.initFrom(").unwrap();
    let (_, loading) = early
        .split_once("preloadCache.startExlsPreload(")
        .expect("schedule launch requests before setting up the window");
    let (_, worker) = loading.split_once("postBoot").expect("post to the owner");
    assert!(worker.contains("Native.ensureLoaded()"));
    assert!(!early.contains("assets.list("));
    let (before_session, session) = setup.split_once("sessionHandle = h").unwrap();
    assert!(!before_session.contains("reserved.join()"));
    let (before_drain, _) = session.split_once("drainOwner()").unwrap();
    assert!(before_drain.contains("reserved.join()"));
    assert!(setup.contains("splashScreen.setOnExitAnimationListener"));
    assert!(
        setup.contains("Build.VERSION.SDK_INT < 35 && view.iconView is android.view.SurfaceView")
    );
    assert!(setup.contains("splashExit.handoff(separateWindow)"));
    let (_, applied) = create.split_once("if (applied) {").unwrap();
    let (_, frame) = applied.split_once("splashExit.afterApply(scene)").unwrap();
    assert!(frame.contains("rootLayout.viewTreeObserver.registerFrameCommitCallback"));
    assert!(frame.contains(
        "dialogHost.topWindow()?.decorView?.viewTreeObserver?.registerFrameCommitCallback(frame)"
    ));
    assert!(before_create
        .contains("window.setBackgroundDrawable(null)\n            canvasView.becomeGround()"));
    assert!(!create.contains("window.setBackgroundDrawable(null)"));
    assert!(activity.contains("window.keepBarIcons { super.onWindowAttributesChanged(params) }"));
}

#[test]
fn android_http_settlement_redaction_and_handle_registration_contracts_hold() {
    let root = hybrid_root();
    let activity =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/ExactActivity.kt"))
            .unwrap();
    let replies =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/OwnerReplies.kt"))
            .unwrap();
    let transport =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/HttpTransport.kt"))
            .unwrap();
    let platform = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/PlatformHttpEngineBackend.kt"),
    )
    .unwrap();

    assert!(
        activity.lines().count() < 1500,
        "ExactActivity.kt must stay under 1500 lines"
    );
    assert!(
        replies.lines().count() < 1500,
        "OwnerReplies.kt must stay under 1500 lines"
    );
    assert!(
        transport.lines().count() < 1500,
        "HttpTransport.kt must stay under 1500 lines"
    );
    assert!(
        platform.lines().count() < 1500,
        "PlatformHttpEngineBackend.kt must stay under 1500 lines"
    );

    // 1. Owner retires each outstanding HTTP request once through OwnerHttpCoordinator across
    //    both abort and reply delivery, and settledness reads tracker.isSettled(...).
    let owner = [activity, replies].join("\n");
    for needle in [
        "httpCoordinator = OwnerHttpCoordinator(",
        "httpCoordinator.abortOnOwner(id)",
        "if (SOURCE_PICTURES && !withheld) forgetPictures()",
        "PICTURE_CACHE -> dispatchPictureFrame(reqs)",
        "httpCoordinator.tracker.isSettled(hasNewRequests)",
        "httpCoordinator.dispatch(",
        "preloadCache.take(r.method, r.url, r.headers, r.body)",
        "preload = preloaded",
        "writes = r.writes",
    ] {
        assert!(
            owner.contains(needle),
            "Android owner missing HTTP settlement wiring `{needle}`"
        );
    }
    assert!(
        !owner.contains("pendingHttp.incrementAndGet()"),
        "Android owner must not track pending HTTP with raw Asymmetric AtomicInteger"
    );

    // 2. Routine HTTP failure logs never include request URLs or raw exception messages.
    assert!(
        !owner.contains("http fail id=$id url=$url"),
        "Android owner must not log full HTTP request URLs on failure"
    );
    assert!(
        !platform.contains("error.message ?: \"http engine error\""),
        "PlatformHttpEngineBackend.kt must not propagate raw HttpException.message"
    );
    assert!(
        !transport.contains("t.message ?: \"timeout\""),
        "HttpTransport.kt must not propagate raw SocketTimeoutException.message"
    );
    assert!(
        !transport.contains("t.message ?: t.javaClass.simpleName"),
        "HttpTransport.kt must not propagate raw Throwable.message"
    );
    for needle in [
        "fun formatHttpFailureLog(id: Long, reply: HttpReply): String",
        "http fail id=$id kind=${reply.failureKind} category=$category",
        "classifyHttpFailureCategory(",
    ] {
        assert!(
            transport.contains(needle),
            "HttpTransport.kt missing bounded failure logging contract `{needle}`"
        );
    }
    assert!(
        platform.contains("classifyHttpEngineError(error,"),
        "PlatformHttpEngineBackend.kt must classify HttpException into bounded category"
    );

    // 3. HttpTransport publishes the per-request ActiveEntry before calling the backend
    //    and coordinates handle installation/cancellation/completion on that entry.
    let put_pos = transport
        .find("active.put(id, slot)")
        .expect("HttpTransport.kt must publish ActiveEntry before execute");
    let exec_pos = transport
        .find("backend().executeWithin(limitMs, method, url, headers, body, writes, maxBytes, priority, withdrawn)")
        .expect("HttpTransport.kt must call its backend with the source's limit");
    assert!(
        put_pos < exec_pos,
        "HttpTransport.execute must publish the per-request entry before starting the backend"
    );
    assert!(
        transport.contains("active.remove(id, entry)"),
        "HttpTransport.execute must remove the matching ActiveEntry instance"
    );
    assert!(
        transport.contains("if (entry != null && !entry.install(handle))"),
        "HttpTransport.execute must install handle through ActiveEntry and clean up if finished/cancelled"
    );

    // JVM regression suite exists outside app/src/main so build.sh never packages it into APKs.
    let jvm_test = root.join("tests/jvm/HttpTransportTest.kt");
    assert!(
        jvm_test.is_file(),
        "expected JVM regression suite at {}",
        jvm_test.display()
    );
}

#[test]
fn a_request_carries_the_limit_of_its_source() {
    let plan = contract::compile(
        r#"type Word = { word: string }

source patient() -> Word:
  url "https://words.example/patient"
  timeout 60000

source plain() -> Word:
  url "https://words.example/plain"

component App:
  resource first = patient() as shape Word else empty()
  resource second = plain() as shape Word else empty()
  view:
    text `${first.word} ${second.word}`
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let insets = SafeAreaInsets::default();
    let mut session = Session::boot(&plan, 1, viewport, insets, FixedMeasure).unwrap();
    let sent = session.take_http_requests();
    let limits: Vec<_> = sent.iter().map(|r| (r.url.as_str(), r.limit)).collect();
    assert_eq!(
        limits,
        [
            ("https://words.example/patient", 60_000),
            ("https://words.example/plain", 0),
        ]
    );
    let rows = exact_loader::exls::encode_for_plan(&plan).unwrap();
    let rows = exact_loader::exls::decode(&rows, Some(&plan), false).unwrap();
    let limits: Vec<_> = rows.pre_url_rows.iter().map(|r| r.limit).collect();
    assert_eq!(limits, [60_000, 0]);
}

/// The host may repeat a read whose connection closed, also one that is a POST. It must not
/// repeat a write.
#[test]
fn a_mutation_uses_the_shared_http_write_rule() {
    let plan = contract::compile(
        r#"type Word = { word: string }

source search(q: string) -> Word:
  url "https://words.example/search"
  method "POST"
  body json

source buy(q: string) -> Word:
  url "https://words.example/buy"
  method "POST"
  body json

source clear() -> Word:
  url "https://words.example/clear"
  method "DELETE"

source visit() -> Word:
  url "https://words.example/visit"

source override_read() -> Word:
  url "https://words.example/override-read"
  header "X-HTTP-Method-Override" "POST"

source override_write() -> Word:
  url "https://words.example/override-write"
  header "X-HTTP-Method-Override" "POST"

component App:
  resource found = search("a") as shape Word else empty()
  resource overridden = override_read() as shape Word else empty()
  mutation bought as shape Word
  mutation cleared as shape Word
  mutation visited as shape Word
  mutation changed as shape Word
  action go:
    send bought = buy("a")
    send cleared = clear()
    send visited = visit()
    send changed = override_write()
  view:
    column:
      text found.word
      button press=go:
        text "Go"
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let insets = SafeAreaInsets::default();
    let mut session = Session::boot(&plan, 1, viewport, insets, FixedMeasure).unwrap();
    let mut sent = session.take_http_requests();
    session.take_and_acknowledge_delta().unwrap();
    let scene = session.snapshot();
    let label = |id| scene.row::<exact_scene::Text>(id).map(|(_, text)| text);
    let (button, generation) = scene
        .all_reading_order()
        .into_iter()
        .filter_map(|id| Some((id, scene.item(id)?)))
        .find(|(_, item)| {
            let mut texts = item.children.iter().filter_map(|&child| label(child));
            texts.any(|text| text == "Go")
        })
        .map(|(id, item)| (id, item.node.generation))
        .unwrap();
    assert!(session.press(scene.header.revision, button, generation, 16));
    sent.extend(session.take_http_requests());
    let writes: Vec<_> = sent.iter().map(|r| (r.url.as_str(), r.write)).collect();
    assert_eq!(
        writes,
        [
            ("https://words.example/search", false),
            ("https://words.example/override-read", false),
            ("https://words.example/buy", true),
            ("https://words.example/clear", true),
            ("https://words.example/visit", false),
            ("https://words.example/override-write", true),
        ]
    );
}
