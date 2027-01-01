//! Route guards and the sign-out fence across windows.
use super::*;

const GUARDED_MULTI_WINDOW_APP: &str = r#"
type Item = {
  title: string,
}

source loadItem() -> Item:
  url "https://notes.example/item"

routes nav:
  home "/" Home:
    secret "/secret" Secret window=reuse:
      when signedIn else redirect login
  login "/login" Login
  notfound NotFound

component App:
  state signedIn = true
  resource item = loadItem() as shape Item else empty()
  action signOut:
    signedIn = false
    nav = reset(nav, "/login")
  action openSecretWindow:
    openWindow(path("secret"))
  provide:
    signOut = signOut
    openSecretWindow = openSecretWindow
    title = item.title
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet

component Home:
  inject:
    signOut: action
    openSecretWindow: action
  view:
    column:
      text "Home"
      button press=signOut testId="sign-out":
        text "Sign Out"
      button press=openSecretWindow testId="open-secret":
        text "Open Secret"

component Secret:
  inject:
    title: string
  view:
    text `Secret ${title}`

component Login:
  view:
    text "Login"

component NotFound:
  props:
    url: string
  view:
    text url
"#;

fn launch_actions() -> &'static str {
    if exact_core_plan::host_facts::NATIVE_SHARE {
        "    openURL(\"https://example.com\")\n    share(text=\"Private\")\n"
    } else if exact_core_plan::ANDROID_URL_BRIDGE {
        "    openURL(\"https://example.com\")\n"
    } else {
        ""
    }
}

fn check_next_press(engine: &mut CoreEngine) {
    let epoch = engine.navigation_epoch();
    let node = find_node(engine, "again");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.navigation_epoch(), epoch);
    assert!(matches!(
        engine.take_window_intents().as_slice(),
        [WindowIntent::Open { .. }]
    ));
    if !launch_actions().is_empty() {
        check_launches(&engine.take_host_commands());
    }
}

fn check_launches(commands: &[exact_core_engine::HostCommand]) {
    use exact_core_engine::HostCommand::{OpenUrl, Share};
    let [OpenUrl(url), rest @ ..] = commands else {
        panic!("missing link: {commands:?}");
    };
    assert_eq!(url, "https://example.com");
    if exact_core_plan::host_facts::NATIVE_SHARE {
        assert!(matches!(rest, [Share(Some(request))] if request.text == "Private"));
    } else {
        assert!(rest.is_empty());
    }
}

#[test]
fn a_background_tab_reset_does_not_fence_the_next_press() {
    let launches = launch_actions();
    let source = format!(
        r#"type Page = {{ hasFocus: bool }}
routes nav:
  tab home "/"
  tab other "/other":
    when page.hasFocus else redirect away
  away "/away"

component App:
  resource page = exactPage() as shape Page
  action again:
{launches}    openWindow("/")
  view:
    button top(nav).name press=again testId="again"
"#
    );
    let app = ExactApp::new(contract::compile(&source).unwrap());
    let mut engine = CoreEngine::new(app.plan(), 1, host(390.)).unwrap();
    engine.attach_app(app.clone(), true, || {});
    engine.open("/").unwrap();
    take_and_ack(&mut engine);
    let original = engine.slot_by_name("nav").unwrap().clone();
    for focused in [false, true] {
        assert_eq!(engine.set_window_focus(focused), Verdict::Accepted);
    }
    assert_ne!(engine.slot_by_name("nav"), Some(&original));
    check_next_press(&mut engine);
}

#[test]
fn a_queued_mutation_cannot_hide_a_sign_out_in_its_continuation() {
    use exact_engine_api::Calls;
    use exact_plan::Value;

    let launches = launch_actions();
    let source = format!(
        r#"routes nav:
  home "/":
    secret "/secret":
      when signedIn else redirect login
  login "/login"

component App:
  state signedIn = true
  mutation result as shape number queue then finish
  action signOut:
    send result = save(1)
    send result = save(2)
  action finish:
{launches}    signedIn = false
    nav = reset(nav, "/login")
  action again:
{launches}    openWindow("/")
  view:
    column:
      if top(nav).name == "login":
        button "Open" press=again testId="again"
      else:
        button "Sign Out" press=signOut testId="sign-out"
"#
    );
    let unguarded = source.replace("      when signedIn else redirect login\n", "");
    for (attached, guarded) in [(false, false), (false, true), (true, false), (true, true)] {
        let plan = contract::compile(if guarded { &source } else { &unguarded }).unwrap();
        assert_eq!(plan.route_guards.is_empty(), !guarded);
        let app = ExactApp::new(plan);
        let mut engine = CoreEngine::new(app.plan(), 1, host(390.)).unwrap();
        if attached {
            engine.attach_app(app.clone(), true, || {});
        }
        engine.open("/").unwrap();
        take_and_ack(&mut engine);
        let node = find_node(&mut engine, "sign-out");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let [first] = engine.take_calls().try_into().ok().expect("first send");
        let reply = Reply::Called(Ok(Value::Number(1.).to_bytes()));
        assert_eq!(engine.deliver(&first.capability, reply), Verdict::Accepted);
        assert_eq!(engine.take_calls().len(), 1, "next queue head");
        assert_eq!(engine.url(), "/login");
        let h = take_and_ack(&mut engine).header;
        assert_eq!(engine.navigation_epoch(), 1);
        assert_eq!(app.auth_epoch(), u64::from(attached && guarded));
        if !launches.is_empty() {
            let ack = Acknowledgement::new(h.session, h.revision, h.generation);
            let commands = engine.take_acknowledged_host_commands(ack);
            if guarded {
                assert!(commands.is_empty(), "attached={attached}: {commands:?}");
            } else {
                check_launches(&commands);
            }
        }
        check_next_press(&mut engine);
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn a_later_continuation_in_the_same_reply_can_launch_after_sign_out() {
    use exact_engine_api::{Calls, Deadlines};
    use exact_plan::Value;

    let source = r#"routes nav:
  home "/":
    secret "/secret":
      when signedIn else redirect login
  login "/login"

component App:
  state signedIn = true
  state ticks = 0
  mutation first as shape number then signOut
  mutation second as shape number then launch
  task spinner when pending(first):
    every(10, tick, wait=update)
  action tick:
    ticks = ticks + 1
  action sendBoth:
    openURL("https://example.com/pending")
    share(text="Pending")
    send first = save(1)
    send second = save(2)
  action signOut:
    openURL("https://example.com/old")
    share(text="Old")
    signedIn = false
    nav = reset(nav, "/login")
  action launch:
    openURL("https://example.com/new")
    share(text="New")
  view:
    button (pending(first) ? "Saving" : "Save") press=sendBoth testId="send"
"#;
    let app = ExactApp::new(contract::compile(source).unwrap());
    let mut engine = CoreEngine::new(app.plan(), 1, host(390.)).unwrap();
    engine.attach_app(app.clone(), true, || {});
    engine.open("/").unwrap();
    take_and_ack(&mut engine);
    let node = find_node(&mut engine, "send");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let [first, second] = engine.take_calls().try_into().ok().expect("two sends");

    // Hold the frame so the spinner waits. Completing `first` disarms
    // the spinner and releases both continuations in declaration order.
    let h = engine.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(engine.live_clock(Box::new(|| 20.)), Verdict::Accepted);
    let reply = || Reply::Called(Ok(Value::Number(1.).to_bytes()));
    assert_eq!(
        engine.deliver(&second.capability, reply()),
        Verdict::Accepted
    );
    assert_eq!(engine.url(), "/");
    assert_eq!(
        engine.deliver(&first.capability, reply()),
        Verdict::Accepted
    );
    assert_eq!(engine.url(), "/login");
    assert_eq!(app.auth_epoch(), 1);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    assert!(engine.take_acknowledged_host_commands(ack).is_empty());
    use exact_core_engine::HostCommand::{OpenUrl, Share};
    let commands = engine.take_host_commands();
    assert!(
        matches!(commands.as_slice(), [OpenUrl(url), Share(Some(request))]
        if url == "https://example.com/new" && request.text == "New"),
        "{commands:?}"
    );
}

#[test]
fn cross_window_auth_fence_rotates_replies_resets_siblings_without_deadlock_and_fences_snapshots() {
    let plan = contract::compile(GUARDED_MULTI_WINDOW_APP).expect("compiles");
    let app = ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"));

    let mut win_a = CoreEngine::new(app.plan(), 10, host(900.0)).expect("win_a");
    win_a.attach_app(app.clone(), true, || {});
    win_a.open("/").expect("open A");
    let _ = take_and_ack(&mut win_a);

    let wakes_b = Arc::new(AtomicUsize::new(0));
    let wakes_b_cb = wakes_b.clone();
    let app_reentrant = app.clone();

    let mut win_b = CoreEngine::new(app.plan(), 20, host(900.0)).expect("win_b");
    // W1 deadlock check: waker re-enters ExactApp during broadcast (collect-unlock-wake MUST not deadlock).
    win_b.attach_app(app.clone(), false, move || {
        let _ = app_reentrant.auth_epoch();
        let _ = app_reentrant.find_window_by_target("exact:entity:secret:/secret");
        wakes_b_cb.fetch_add(1, Ordering::SeqCst);
    });
    win_b.open("/secret").expect("open B on guarded secret");
    let rev_b_before = take_and_ack(&mut win_b);
    let b_ids_before: Vec<u64> = rev_b_before.entries.iter().map(|e| e.visit).collect();

    // Capture a live pre-fence HTTP capability on Window B AND a pre-fence NavSnapshot.
    let pre_fence_work = win_b.take_work();
    assert_eq!(pre_fence_work.len(), 1);
    let stale_cap = pre_fence_work[0].capability.clone();
    let pre_fence_snap = win_b
        .export_nav_snapshot()
        .expect("export pre-fence snapshot");

    // Sign out in Window A via `reset(nav, "/login")` -> bumps auth_epoch and wakes Window B.
    let sign_out = find_node(&mut win_a, "sign-out");
    assert_eq!(win_a.post(Event::Press { node: sign_out }), Verdict::Queued);
    assert_eq!(win_a.run(), Verdict::Accepted);
    assert_eq!(app.auth_epoch(), 1);
    assert_eq!(wakes_b.load(Ordering::SeqCst), 1);

    // W1: Delivering pre-fence HTTP reply to Window B MUST fail with StaleGeneration
    // AND sync_auth_fence resets Window B to `/login` with strictly disjoint VisitIds!
    let deliver_verdict = win_b.deliver(
        &stale_cap,
        Reply::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"title":"Leaked"}"#.to_vec(),
        },
    );
    assert_eq!(deliver_verdict, Verdict::StaleGeneration);
    assert_eq!(win_b.url(), "/login");
    let rev_b_after = take_and_ack(&mut win_b);
    let b_ids_after: Vec<u64> = rev_b_after.entries.iter().map(|e| e.visit).collect();
    assert!(b_ids_after.iter().all(|id| !b_ids_before.contains(id)));

    // Secondary guarded Window B also receives internal WindowIntent::Close { force: true }.
    assert_eq!(
        win_b.take_window_intents(),
        vec![WindowIntent::Close {
            force: true,
            issued_epoch: 1,
        }]
    );

    // W1: Restoring the pre-fence NavSnapshot (stale auth_epoch == 0) MUST be refused!
    assert!(win_b.restore_nav_snapshot(&pre_fence_snap).is_err());
    assert_eq!(win_b.url(), "/login");

    // W1: Corrupted NavSnapshot (matching epoch, corrupted entry.id >= next) MUST be refused!
    let mut bad = NavSnapshot::decode(&pre_fence_snap).unwrap();
    bad.auth_epoch = 1;
    bad.router.next = 0;
    assert!(win_b.restore_nav_snapshot(&bad.encode().unwrap()).is_err());

    // Valid snapshot exported at current epoch restores cleanly.
    let fresh_snap = win_a.export_nav_snapshot().expect("export post-fence snap");
    let mut win_c = CoreEngine::new(app.plan(), 30, host(900.0)).expect("win_c");
    win_c.attach_app(app.clone(), true, || {});
    win_c.open("/").expect("open C");
    win_c
        .restore_nav_snapshot(&fresh_snap)
        .expect("fresh valid snapshot restores");
    assert_eq!(win_c.url(), "/login");
}

#[test]
fn settled_guards_hold_suppress_visit_fetches_and_evaluate_after_derives_and_replies_1212_001() {
    let src = r#"
type Session = {
  signedIn: bool,
}

type SecretDoc = {
  body: string,
}

source getSession() -> Session:
  url "https://notes.example/session"

source loadSecret() -> SecretDoc:
  url "https://notes.example/secret-doc"

routes nav pending=AuthSplash:
  home "/" Home:
    secret "/secret" Secret:
      when canEnter else redirect login
      child "/secret/child" Child
  login "/login" Login
  notfound NotFound

component App:
  state forceOut = false
  resource session = getSession() as shape Session else empty()
  derive canEnter = session.signedIn && !forceOut
  action kickOut:
    forceOut = true
  provide:
    kickOut = kickOut
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet

component AuthSplash:
  view:
    text "Checking session..." testId="pending-splash"

component Home:
  view:
    text "Home"

component Secret:
  state enabled = true
  resource doc = loadSecret() when enabled as shape SecretDoc else empty()
  inject:
    kickOut: action
  view:
    column:
      text doc.body testId="secret-body"
      button press=kickOut testId="kick-out":
        text "Kick"

component Child:
  view:
    text "Secret Child" testId="secret-child"

component Login:
  view:
    text "Login" testId="login-screen"

component NotFound:
  props:
    url: string
  view:
    text url
"#;
    let plan = contract::compile(src).expect("settled guard app compiles");
    let app = ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"));
    let mut engine = CoreEngine::new(app.plan(), 1, host(800.0)).expect("engine");
    engine.attach_app(app.clone(), true, || {});

    // 1. Cold open to `/secret/child` (inherits parent guard from `secret`!):
    //    `session` is unsettled -> MUST enter `Hold` (URL stays `/secret/child`,
    //    `pending-splash` renders, and ONLY `getSession` is called — 0 `loadSecret` calls!).
    let url = engine.open("/secret/child").expect("cold open");
    assert_eq!(url, "/secret/child", "Hold must not mutate Router URL");
    let _hold_rev = take_and_ack(&mut engine);
    // Pending splash is mounted; secret child is NOT mounted during Hold!
    let _splash = find_node(&mut engine, "pending-splash");
    assert!(matches!(
        engine.sync(Question::Find {
            test_id: "secret-child".into()
        }),
        Ok(Answered::Node(None))
    ));
    let work = engine.take_work();
    assert_eq!(
        work.len(),
        1,
        "only R(guard) getSession may fire during Hold"
    );
    assert!(work[0].url.contains("/session"), "got {}", work[0].url);

    // 2. Deliver `getSession -> { signedIn: true }`:
    //    Guard evaluates AFTER reply + derive `canEnter`, flips Hold -> Allow in place
    //    (same URL, mounts `secret-child`, and now fires `loadSecret`!).
    let cap = work[0].capability.clone();
    let deliver_ok = engine.deliver(
        &cap,
        Reply::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"signedIn":true}"#.to_vec(),
        },
    );
    assert_eq!(deliver_ok, Verdict::Accepted);
    assert_eq!(engine.url(), "/secret/child");
    let _ = take_and_ack(&mut engine);
    let _child = find_node(&mut engine, "secret-child");
    let after_work = engine.take_work();
    assert_eq!(after_work.len(), 1);
    assert!(
        after_work[0].url.ends_with("/secret-doc"),
        "visit-owned resource fires once guard settles Allow: {after_work:?}"
    );

    // 3. Open a fresh session on `/secret` and settle `getSession -> { signedIn: false }`:
    //    Hold -> Redirect replaces/opens `/login` cleanly!
    let mut denied = CoreEngine::new(app.plan(), 2, host(800.0)).expect("denied");
    denied.attach_app(app.clone(), true, || {});
    assert_eq!(denied.open("/secret").unwrap(), "/secret");
    let _ = take_and_ack(&mut denied);
    let dwork = denied.take_work();
    assert_eq!(dwork.len(), 1);
    assert!(dwork[0].url.contains("/session"));
    assert_eq!(
        denied.deliver(
            &dwork[0].capability,
            Reply::Response {
                status: 200,
                headers: vec![("content-type".into(), "application/json".into())],
                body: br#"{"signedIn":false}"#.to_vec(),
            },
        ),
        Verdict::Accepted
    );
    assert_eq!(denied.url(), "/login");
}

#[test]
fn sibling_login_ends_queued_calls() {
    // Compiled sources and app.ts share Calls. Uploads and downloads inside
    // app.ts end with their enclosing call. Kept sends have separate transport
    // tickets that survive for the same owner (kept_mutations_tests::reset).
    sibling_login_queue(false, Handler::Count);
}

#[test]
fn sibling_login_ends_queued_http() {
    sibling_login_queue(true, Handler::Count);
}

#[test]
fn sibling_login_keeps_the_send_from_the_first_failure() {
    sibling_login_queue(true, Handler::Send);
}

#[test]
fn sibling_login_survives_a_reset_in_the_handler() {
    sibling_login_queue(false, Handler::Reset);
}

#[test]
fn sibling_login_survives_a_refused_handler() {
    sibling_login_queue(false, Handler::Refuse);
}

#[test]
fn sibling_login_ends_a_save_waiting_after_a_refused_continuation() {
    sibling_login_queue(false, Handler::RefuseFirst);
}

enum Handler {
    RefuseFirst,
    Count,
    Send,
    Reset,
    Refuse,
}

fn sibling_login_queue(http: bool, handler: Handler) {
    use exact_engine_api::Calls;
    use exact_plan::Value;

    let extra = match handler {
        Handler::Count | Handler::RefuseFirst => "",
        Handler::Send => "\n      if next == 1:\n        send retry = save()",
        Handler::Reset => "\n      nav = reset(nav, \"/\")",
        Handler::Refuse => "\n      successes = range(next + 0.5).length",
    };
    let done = if matches!(handler, Handler::RefuseFirst) {
        "successes = failures == 0 ? range(successes + 0.5).length : successes + 1"
    } else {
        "successes = successes + 1"
    };
    let declaration = if http {
        "source save() -> number:\n  method POST\n  url \"https://notes.example/save\"\n"
    } else {
        ""
    };
    let source = format!(
        r#"{declaration}
routes nav:
  home "/"
  detail "/detail":
    when signedIn else redirect home
component App:
  state signedIn = true
  state failures = 0
  state successes = 0
  state codes = ""
  mutation saved as shape number queue then done
    on failed(e):
      let next = failures + 1
      failures = next
      codes = codes + e.code{extra}
  mutation retry as shape number queue then done
  action done:
    {done}
  action saveOne:
    send saved = save()
  action signOut:
    nav = reset(nav, "/")
  view:
    column:
      button "Save" press=saveOne testId="save"
      button "Sign out" press=signOut testId="reset"
"#
    );
    let app = ExactApp::new(contract::compile(&source).unwrap());
    let start = |id| {
        let mut engine = CoreEngine::new(app.plan(), id, host(390.)).unwrap();
        engine.attach_app(app.clone(), id == 1, || {});
        engine.open("/").unwrap();
        take_and_ack(&mut engine);
        engine
    };
    let press = |engine: &mut CoreEngine, name| {
        let node = find_node(engine, name);
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    };
    let take = |engine: &mut CoreEngine| {
        if http {
            let [work] = engine.take_work().try_into().ok().expect("one request");
            (
                work.capability,
                Reply::Response {
                    status: 200,
                    headers: vec![],
                    body: b"1".to_vec(),
                },
            )
        } else {
            let [call] = engine.take_calls().try_into().ok().expect("one call");
            (
                call.capability,
                Reply::Called(Ok(Value::Number(1.).to_bytes())),
            )
        }
    };
    let (mut window, mut other) = (start(1), start(2));
    press(&mut window, "save");
    press(&mut window, "save");
    let (old, reply) = take(&mut window);
    if matches!(handler, Handler::RefuseFirst) {
        assert_ne!(window.deliver(&old, reply), Verdict::Accepted);
        assert!(window.take_calls().is_empty());
        let ticket = window.next_ticket();
        press(&mut other, "reset");
        assert!(window.sync_auth_fence());
        assert_eq!(window.next_ticket(), ticket);
        assert!(window.take_calls().is_empty());
    } else {
        press(&mut other, "reset");
        assert_eq!(window.deliver(&old, reply), Verdict::StaleGeneration);
    }
    // Only the first HTTP write could have reached the server.
    let (failures, codes) = match handler {
        Handler::Refuse => (0., ""),
        Handler::RefuseFirst => (1., "error"),
        _ if http => (2., "unknownoffline"),
        _ => (2., "errorerror"),
    };
    assert_eq!(
        window.slot_by_name("failures"),
        Some(&Value::Number(failures))
    );
    assert_eq!(window.slot_by_name("codes"), Some(&Value::str(codes)));
    if !matches!(handler, Handler::Send) {
        press(&mut window, "save");
    }
    let (new, reply) = take(&mut window);
    assert_eq!(window.deliver(&new, reply), Verdict::Accepted);
    assert_eq!(window.slot_by_name("successes"), Some(&Value::Number(1.)));
    assert_eq!(
        window.slot_by_name("failures"),
        Some(&Value::Number(failures))
    );
}

#[test]
fn sibling_login_withdraws_collected_model_commands() {
    use exact_engine_api::Calls;
    let plan = contract::compile(
        r#"routes nav:
  home "/"
  detail "/detail":
    when signedIn else redirect home
component App:
  state signedIn = true
  state reason = ""
  mutation shown as shape bool queue
    on failed(e):
      reason = e.message
  action load:
    send shown = loadModel("world", "stage", "https://example.org/next.model")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Load" press=load testId="load"
"#,
    )
    .unwrap();
    let app = ExactApp::new(plan);
    let mut engine = CoreEngine::new(app.plan(), 1, host(390.)).unwrap();
    engine.attach_app(app.clone(), true, || {});
    engine.open("/").unwrap();
    take_and_ack(&mut engine);
    let node = find_node(&mut engine, "load");
    for _ in 0..2 {
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    assert!(engine.take_calls().is_empty());
    app.broadcast_fence(2, "/".into());
    assert!(engine.sync_auth_fence());
    assert!(engine.pop_model_send().is_none());
    assert_eq!(
        engine.slot_by_name("reason"),
        Some(&exact_plan::Value::str("Login changed"))
    );
}
