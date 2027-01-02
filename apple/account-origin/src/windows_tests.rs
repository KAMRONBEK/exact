//! Two windows of the signed-in release editor over one origin, with one Keychain, one provider
//! and one carrier (LLP 1172.009.001). Each scenario runs with every fault that it must notice.
use super::*;
use crate::carrier::{Request, SendDone};
use crate::view::{exact_account_view_error, exact_account_view_free, exact_account_view_run};
use crate::windows::Mount;
use exact_engine_api::Engine as _;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;
use support::{acknowledge, post, Backend, Loopback, Signal, World};

#[path = "../tests/support/mod.rs"]
pub(crate) mod support;

#[cfg(feature = "account-modules")]
#[path = "modules_tests.rs"]
mod modules;

/// A fault of the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Seed {
    #[default]
    None,
    /// A cancelled request is known by its ticket alone.
    ByTicket,
    /// A closed window's requests go on.
    KeepsRequests,
    /// A window keeps its view when the login changes.
    LeavesOneOut,
}

const A: u64 = 3;
const B: u64 = 4;
const BOUND: Duration = Duration::from_secs(60);

/// The app: its windows and the mount that each has a view of.
struct App {
    origin: AccountOrigin<Backend, NativeDirectory, Many>,
    carrier: Arc<Loopback>,
    signal: Arc<Signal>,
    views: BTreeMap<u64, u64>,
    /// How often the login changed and every view was taken out.
    left: usize,
    /// Requests that the provider answers only when it is told to, whatever is cancelled.
    late: Vec<(Request, SendDone)>,
}

impl App {
    /// Two windows that open while the start thread still reads the store.
    fn launch(world: &World) -> Self {
        let (origin, carrier, signal) = world.begins(None);
        let views = BTreeMap::new();
        let mut app = Self {
            origin,
            carrier,
            signal,
            views,
            left: 0,
            late: Vec::new(),
        };
        app.open(A);
        app.open(B);
        app.settle();
        app
    }

    /// The windows signed in as acct-a, each with its profile request held by the carrier.
    fn signed_in(world: &World, seed: Seed) -> Self {
        let mut app = Self::launch(world);
        app.carrier.hold.store(true, SeqCst);
        app.carrier.pick("acct-a");
        app.press(A, "sign-in");
        assert_eq!(app.states(), ["signed-in"; 2]);
        app.origin.shown.seed = seed;
        app
    }

    fn open(&mut self, id: u64) {
        self.open_at(id, "/");
    }

    fn open_at(&mut self, id: u64, url: &str) {
        self.origin.open_window(id, url);
        self.views.insert(id, 0);
    }

    fn close(&mut self, id: u64) {
        self.origin.close_window(id);
        self.views.remove(&id);
        self.settle();
    }

    /// One turn of the host: pump, take the views out when the login changed, and present.
    fn turn(&mut self) {
        self.origin.pump();
        let mounts: BTreeMap<_, _> = (self.views.keys())
            .map(|&id| (id, self.origin.mount_in(id)))
            .collect();
        if self.origin.leaving() {
            assert!(
                mounts.values().all(|mount| *mount == 0),
                "a window keeps its view: {mounts:?}"
            );
            self.left += 1;
            self.origin.views_gone();
        }
        self.views = mounts;
        for (_, mount) in self.views.iter().filter(|(_, mount)| **mount != 0) {
            acknowledge(self.origin.engine_for(*mount).unwrap());
        }
    }

    fn settle(&mut self) {
        let deadline = Instant::now() + BOUND;
        loop {
            let seen = self.signal.count();
            self.turn();
            let waiting = self.origin.outstanding() > self.carrier.held() + self.late.len();
            let door = self.origin.door.as_ref().is_some_and(|door| door.settled());
            let shown = self.views.values().all(|mount| *mount != 0);
            if !waiting && shown && door && self.signal.count() == seen {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the origin never settled: {:?}",
                self.origin.door.as_ref().and_then(|door| door.failure())
            );
            let soon = Instant::now() + Duration::from_millis(5);
            self.signal
                .after(seen, self.origin.deadline().map_or(soon, |at| at.min(soon)));
        }
    }

    fn engine(&mut self, id: u64) -> &mut AccountEngine {
        self.origin.engine_for(self.views[&id]).unwrap()
    }

    fn press(&mut self, id: u64, control: &str) {
        post(self.engine(id), control, None);
        self.settle();
    }

    fn add(&mut self, id: u64, title: &str) {
        post(self.engine(id), "draft", Some(title));
        self.press(id, "add");
    }

    fn states(&mut self) -> Vec<String> {
        self.each(|engine| support::account(engine).0)
    }

    /// What each window shows of the provider's answer.
    fn profiles(&mut self) -> Vec<Option<String>> {
        self.each(|engine| support::profile(engine))
    }

    fn notes(&mut self) -> Vec<Vec<String>> {
        self.each(support::titles)
    }

    fn each<T>(&mut self, read: impl Fn(&mut AccountEngine) -> T) -> Vec<T> {
        let ids: Vec<_> = self.views.keys().copied().collect();
        ids.into_iter().map(|id| read(self.engine(id))).collect()
    }

    /// The request that window `id` has in flight, and its ticket.
    fn asked(&self, id: u64) -> (u64, exact_engine_api::Ticket) {
        let mut flights = self.origin.in_flight.iter();
        let found = flights.find_map(|(request, flight)| {
            let (window, ticket) = flight.asked?;
            (window == id).then_some((*request, ticket))
        });
        found.expect("the window asks for its profile")
    }

    fn unlock(&mut self) {
        let seen = self.signal.count();
        self.origin.protected_data_available();
        self.signal.after(seen, Instant::now() + BOUND);
        self.settle();
    }

    fn waiting_for_login(&mut self) -> bool {
        // SAFETY: the view is freed while its origin is still mounted.
        unsafe {
            let view = self.view(A);
            let waiting = crate::view::exact_account_view_waiting_for_login(view);
            exact_account_view_free(view);
            waiting
        }
    }

    fn view(&mut self, id: u64) -> *mut c_void {
        // SAFETY: each scenario frees its views before the origin goes.
        unsafe { AccountOrigin::view_in((&mut self.origin).into(), id) }
    }
}

/// A view whose engine is no longer shown is refused; then it is freed.
fn refused(view: *mut c_void) {
    let mut len = 0;
    // SAFETY: the origin made the view and is live; the text is lent until its next call.
    let why = unsafe {
        assert!(!exact_account_view_run(view));
        let why = exact_account_view_error(view, &mut len);
        std::str::from_utf8(std::slice::from_raw_parts(why, len)).unwrap()
    };
    assert!(why.starts_with("StaleGeneration"), "{why}");
    // SAFETY: nothing calls the view again.
    unsafe { exact_account_view_free(view) };
}

/// `scenario` passes as built, and fails under each of `seeds` for the reason beside it.
fn seeded(scenario: impl Fn(Seed), seeds: &[(Seed, &str)]) {
    scenario(Seed::None);
    for (seed, reason) in seeds {
        let failed = catch_unwind(AssertUnwindSafe(|| scenario(*seed)));
        let why = failed.expect_err("a fault is noticed");
        let why = why.downcast::<String>().expect("a formatted reason");
        assert!(
            why.contains(reason),
            "{seed:?} is noticed for {reason:?}: {why}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_collection_divider_resizes_the_signed_in_view() {
    use crate::view::{
        exact_account_view_open, exact_account_view_resize, exact_account_view_set_split_width,
    };
    let actions = r#"  action hide:
    hidePane("notes")
  action show:
    showPane("notes")
"#;
    let panes = r#"      button "Hide" press=hide testId="hide"
      button "Show" press=show testId="show"
      text `${paneHidden(nav, "notes")}`
"#;
    let world = World::local().with(
        true,
        &[
            (
                ":\n    note \"/notes/:id\"",
                " split width=320 minPane=240 maxPane=400 minWidth=600",
            ),
            ("  action home:", actions),
            ("      if !signedIn && !failed(account)", panes),
        ],
    );
    let mut app = App::signed_in(&world, Seed::None);
    let view = app.view(A);
    let url = b"/notes/1";
    // SAFETY: the origin owns the live view throughout and the URL spans the supplied length.
    unsafe {
        assert!(exact_account_view_resize(view, 960., 800., 16.));
        assert!(exact_account_view_open(view, url.as_ptr(), url.len()));
    }
    let check = |app: &mut App, width| {
        app.settle();
        app.engine(A).measured(|core| {
            let columns = core.column_rects();
            assert_eq!(columns[0].visible.then_some(columns[0].width_px), width);
            Verdict::Idle
        });
    };
    check(&mut app, Some(320));
    for (report, width) in [(336, Some(336)), (0, None), (u32::MAX, Some(336))] {
        // SAFETY: the view is live and exclusively borrowed for the report.
        assert!(unsafe { exact_account_view_set_split_width(view, 1, report) } >= 0);
        check(&mut app, width);
    }
    app.press(A, "hide");
    check(&mut app, None);
    app.press(A, "show");
    check(&mut app, Some(336));
    // SAFETY: the view is no longer used.
    unsafe { exact_account_view_free(view) };
}

/// The editor with a button `hush`, after which its window asks for no profile.
fn hushing() -> World {
    let added = [
        ("  resource account = ", "  state hushed = false\n"),
        (" as shape Profile else", " && !hushed"),
        ("  action home:\n", "  action hush:\n    hushed = true\n"),
        (
            "        button \"Sign out\"",
            "        button \"Hush\" press=hush testId=\"hush\"\n",
        ),
    ];
    World::new().with(false, &added)
}

/// The editor with a button `look`, which reads what the host measured of its window, of the
/// notes' list as a view and of its scroll view.
fn measuring() -> World {
    let look = "  action look:\n    seen = `${screen.safeAreaTop} ${screen.keyboardHeight} \
                ${match box.observations { case some(o) => match o.layoutMargins { case some(m) => `${m.left}`, case none => \"none\" }, case none => \"none\" }} \
                ${match box.scroll { case some(s) => `${s.adjustedContentInset.top}`, case none => \"none\" }}`\n";
    let types = "type Screen = { safeAreaTop: number, keyboardHeight: number }\n\
                 type Insets = { top: number }\ntype Margins = { left: number }\n\
                 type Scrolling = { adjustedContentInset: Insets }\n\
                 type Marks = { layoutMargins: Margins? }\n\
                 type Box = { scroll: Scrolling?, observations: Marks? }\n";
    let states = "  state seen = \"\"\n  resource screen = exactViewport() as shape Screen\n  \
                  resource box = exactGeometry(\"list\") as shape Box\n";
    let added = [
        ("type Clock = {", types),
        ("  resource account = ", states),
        ("  action home:\n", look),
        (
            "        button \"Sign out\"",
            "        button \"Look\" press=look testId=\"look\"\n",
        ),
        ("testId=\"notes\":", "id=\"list\" "),
    ];
    World::local().with(true, &added)
}

/// The host measures its window and its mounted views for the engine of the window that shows
/// them, through the session's own entries.
#[test]
fn a_view_passes_on_what_its_host_measured() {
    use crate::view::measured as host;
    use exact_apple_session::{LayoutRegions, ViewportSample};
    use exact_engine_api::{Acknowledgement, ContentOwnerId, SafeAreaInsets, ScrollMeasurement};
    let world = measuring();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    let look = |app: &mut App, id| {
        app.press(id, "look");
        let seen = app.engine(id).slot("seen");
        seen.and_then(exact_plan::Value::as_str).unwrap().to_owned()
    };
    assert_eq!(look(&mut app, A), "0 0 none none");

    let view = app.view(A);
    let edges = |top, left| SafeAreaInsets {
        top,
        left,
        ..Default::default()
    };
    let wakes = app.signal.count();
    // SAFETY: the origin made the view and is live, for this call and those below.
    let owed =
        unsafe { host::exact_session_resize_with_insets(view, 390., 844., 16., edges(59., 0.)) };
    assert_eq!(owed, 1, "the window's insets");
    assert!(
        app.signal.count() > wakes,
        "the host pumps what a handler asked for"
    );
    let sample = ViewportSample {
        width: 390.,
        height: 844.,
        font: 16.,
        safe_area: edges(59., 0.),
        keyboard_height: 300.,
        ..Default::default()
    };
    // SAFETY: as above, with a readable sample.
    let owed = unsafe { host::exact_session_resize_placed(view, &sample, 0.) };
    assert_eq!(owed, 0, "nothing on screen reads the keyboard");
    let engine = app.engine(A);
    let header = engine.take_revision().unwrap().unwrap().header;
    let revision = header.revision;
    let shown = Acknowledgement::new(header.session, revision, header.generation);
    assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
    let mut list = ContentOwnerId {
        node: 0,
        generation: 0,
    };
    let mut prior = ScrollMeasurement::default();
    let next = |list: &mut _, prior: &mut _| {
        let (mut cursor, mut fields) = (0, 0);
        // SAFETY: as above, with writable outputs.
        unsafe {
            host::exact_session_next_scroll_sample(view, &mut cursor, list, &mut fields, prior)
        }
    };
    assert_eq!(next(&mut list, &mut prior), 1, "a list without a report");
    let report = |list, adjusted| {
        let sample = ScrollMeasurement {
            adjusted,
            ..Default::default()
        };
        // SAFETY: as above, with a readable sample.
        unsafe { host::exact_session_update_scroll_geometry(view, revision, list, &sample) }
    };
    assert_eq!(report(list, edges(30., 0.)), 1, "the scroll view");
    let (mut cursor, mut measured) = (0, list);
    // SAFETY: as above, with writable outputs.
    let fields =
        unsafe { host::exact_session_next_view_geometry(view, &mut cursor, &mut measured) };
    assert!(fields != 0 && measured == list, "the list as a view");
    let mut regions = LayoutRegions {
        present: true,
        ..LayoutRegions::none()
    };
    // The layout margins, from the top edge clockwise.
    regions.edges[1] = [0., 0., 0., 20.];
    // SAFETY: as above, with a readable report.
    let owed = unsafe {
        host::exact_session_update_view_geometry(
            view,
            revision,
            list,
            &regions,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(owed, 1, "the list's margins");
    app.settle();
    assert_eq!(next(&mut list, &mut prior), 2, "the report is kept");
    assert_eq!(prior.adjusted.top, 30.);
    assert_eq!(look(&mut app, A), "59 300 20 30");
    assert_eq!(look(&mut app, B), "0 0 none none", "another window");
    assert_eq!(report(list, edges(f32::NAN, 0.)), -1);
    assert_eq!(look(&mut app, A), "59 300 20 30", "a refused report");
    // SAFETY: nothing calls the view again.
    unsafe { exact_account_view_free(view) };
}

#[test]
fn a_window_cancels_its_own_request_and_no_other_with_the_same_ticket() {
    seeded(
        |seed| {
            let world = hushing();
            let mut app = App::signed_in(&world, seed);
            let ((a, ticket), (_, same)) = (app.asked(A), app.asked(B));
            assert_eq!(ticket, same, "the engines number their requests alike");
            app.press(A, "hush");
            assert_eq!(
                app.carrier.cancels(),
                [a],
                "the requests that were cancelled"
            );
            app.carrier.release();
            app.settle();
            let b = Some("acct-a".to_owned());
            assert_eq!(app.profiles()[1], b);
        },
        &[(Seed::ByTicket, "the requests that were cancelled")],
    );
}

#[test]
fn a_closed_window_ends_its_requests_and_leaves_the_others() {
    seeded(
        |seed| {
            let world = World::new();
            let mut app = App::signed_in(&world, seed);
            app.add(A, "from A");
            let (a, _) = app.asked(A);
            let view = app.view(A);
            app.close(A);
            assert_eq!(
                app.carrier.cancels(),
                [a],
                "the requests of the closed window"
            );
            refused(view);
            app.carrier.release();
            app.open(5);
            app.settle();
            assert_eq!(app.states(), ["signed-in"; 2]);
            assert_eq!(
                app.profiles(),
                [Some("acct-a".into()), Some("acct-a".into())]
            );
            assert_eq!(app.notes(), [["from A"]; 2]);
        },
        &[(Seed::KeepsRequests, "the requests of the closed window")],
    );
}

#[test]
fn every_window_leaves_at_a_sign_out_and_a_late_answer_reaches_no_one() {
    seeded(
        |seed| {
            let world = World::new();
            let mut app = App::signed_in(&world, seed);
            app.add(A, "from A");
            let (a, b) = (app.asked(A).0, app.asked(B).0);
            app.late = std::mem::take(&mut *app.carrier.held.lock().unwrap());
            let old = [app.view(A), app.view(B)];
            let left = app.left;
            app.press(B, "sign-out");
            assert_eq!(app.left, left + 1);
            assert_eq!(app.states(), ["signed-out"; 2]);
            assert_eq!(app.carrier.cancels(), [a, b]);
            app.carrier.pick("acct-b");
            app.press(B, "sign-in");
            app.carrier.release();
            app.settle();
            let stale = app.origin.stale();
            for (request, done) in std::mem::take(&mut app.late) {
                app.carrier.send(request, done);
            }
            app.settle();
            assert_eq!(app.origin.stale(), stale + 2);
            assert_eq!(
                app.profiles(),
                [Some("acct-b".into()), Some("acct-b".into())]
            );
            assert_eq!(app.notes(), [[""; 0]; 2]);
            // A menu can keep a view on the stack past its login: it is freed later.
            old.into_iter().for_each(refused);
        },
        &[(Seed::LeavesOneOut, "a window keeps its view")],
    );
}

#[test]
fn windows_that_wait_for_the_start_open_from_its_read() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    app.add(B, "first");
    drop(app);
    world.let_go();
    let here = std::thread::current().id();
    let calls = || {
        let all = world.keychain.threads.lock().unwrap();
        all.iter().filter(|(_, thread)| *thread == here).count()
    };
    let before = calls();
    let (mut origin, _carrier, signal) = world.begins::<Many>(None);
    for id in [A, B] {
        origin.open_window(id, "/");
    }
    let deadline = Instant::now() + BOUND;
    while !origin.active() {
        let seen = signal.count();
        origin.pump();
        if !origin.active() {
            signal.after(seen, deadline);
        }
        assert!(Instant::now() < deadline, "the origin never opened");
    }
    assert!(origin.partition().is_some());
    assert_eq!(calls(), before, "Keychain calls on the pumping thread");
}

#[test]
fn a_window_that_closes_ends_its_sign_in_at_once() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.hold_tokens.store(true, SeqCst);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    let held = app.carrier.held_tokens();
    assert_eq!(held.len(), 1);
    app.origin.close_window(A);
    assert_eq!(app.carrier.cancels(), held);
}

#[test]
fn a_window_whose_partition_is_refused_shows_its_engine_again() {
    let (mut mount, mut count) = (Mount::default(), 0);
    let (outside, inside) = (Some((7, Phase::Outside)), Some((7, Phase::Inside)));
    assert!(mount.follow(outside, false, &mut count));
    assert_eq!(mount.id, 1);
    assert!(mount.follow(inside, false, &mut count));
    assert_eq!(mount.id, 0, "its first read has not landed");
    assert!(!mount.follow(inside, false, &mut count));
    assert!(mount.follow(outside, false, &mut count));
    assert_eq!(mount.id, 2);
    assert!(mount.follow(inside, true, &mut count));
    assert_eq!(mount.id, 3);
}

#[test]
fn a_window_that_the_app_asks_for_is_the_hosts_to_open() {
    let world = World::with_another_window();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    post(app.engine(A), "note-link", None);
    assert!(matches!(
        app.engine(A).pop_window_intent(),
        Some(exact_engine_api::WindowIntent::Open { url, reuse: false, target_id: None, .. }) if url == "/notes/42"
    ));
    assert!(app.engine(A).pop_window_intent().is_none());
    assert_eq!(app.engine(A).url(), "/");
    post(app.engine(A), "another", None);
    let intent = app.engine(A).pop_window_intent();
    let Some(exact_engine_api::WindowIntent::Open { url, .. }) = intent else {
        panic!("the app asked for no window: {intent:?}");
    };
    app.open_at(5, &url);
    app.settle();
    assert_eq!(app.engine(5).url(), "/notes/other");
    assert_eq!(app.engine(A).url(), "/");
    app.press(B, "sign-out");
    assert_eq!(
        app.engine(5).url(),
        "/",
        "the place of the login that ended"
    );
}

#[test]
fn the_sheet_belongs_to_the_window_that_signs_in() {
    let world = World::local();
    let mut app = App::launch(&world);
    assert_eq!(app.origin.signing_in(), 0);
    app.carrier.hold_tokens.store(true, SeqCst);
    app.carrier.pick("acct-a");
    app.press(B, "sign-in");
    assert_eq!(app.origin.signing_in(), B);
    app.carrier.release();
    app.settle();
    assert_eq!(
        (app.origin.signing_in(), app.states()),
        (0, vec!["signed-in".into(); 2])
    );
}

#[test]
fn quitting_saves_what_every_window_added() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    for (id, title) in [(A, "from A"), (B, "from B")] {
        post(app.engine(id), "draft", Some(title));
        post(app.engine(id), "add", None);
    }
    app.origin.finish(BOUND);
    assert_eq!(app.origin.phase(), Some(Phase::Outside));
    drop(app);
    let mut notes = App::launch(&world).notes();
    notes.iter_mut().for_each(|titles| titles.sort());
    assert_eq!(notes, [["from A", "from B"]; 2]);
}

#[cfg(all(target_vendor = "apple", exact_root_settings))]
#[test]
fn both_windows_restore_the_account_preference_after_relaunch() {
    use exact_plan::Value;
    let world = World::with_theme();
    let mut app = App::signed_in(&world, Seed::None);
    let _clear = support::ClearTheme(app.origin.partition().unwrap());
    let themes = |app: &mut App| app.each(|engine| engine.slot("theme").unwrap().clone());
    assert_eq!(themes(&mut app), vec![Value::str("auto"); 2]);
    post(app.engine(A), "draft", Some("dark"));
    app.press(A, "choose");
    assert_eq!(themes(&mut app), vec![Value::str("dark"); 2]);
    drop(app);
    world.let_go();
    let mut reopened = App::launch(&world);
    assert_eq!(reopened.states(), ["signed-in"; 2]);
    assert_eq!(themes(&mut reopened), vec![Value::str("dark"); 2]);
}

#[cfg(feature = "app-sources")]
pub(crate) mod kept_secrets {
    use super::*;
    use exact_js_ibex::IbexAppCarrier;
    use exact_service_secrets::SecretStore;

    struct Kept;

    impl SecretStore for Kept {
        fn read(&self, name: &str) -> Result<Option<String>, String> {
            Ok((name == "totp.entries").then(|| "private".into()))
        }

        fn write(&self, _: &str, _: Option<Option<&str>>, _: Option<&str>) -> Result<bool, String> {
            unreachable!()
        }
    }

    pub(crate) fn install(carrier: IbexAppCarrier) -> Result<IbexAppCarrier, String> {
        carrier.with_secret_store(Arc::new(Kept))
    }

    #[test]
    fn each_login_reads_the_app_secret() {
        let world = World::local().with(
            true,
            &[
                (
                    "  resource account =",
                    "  resource status = checkKey() as shape string else empty()\n",
                ),
                (
                    "      if !signedIn && !failed(account)",
                    "      text status\n",
                ),
            ],
        );
        let source = r#"import {read} from "exact:secrets";
async function checkKey() { return await read("totp.entries") === null ? "empty" : "kept" }
export { checkKey };"#;
        let range = source.find("export {").unwrap()..source.len();
        let names = [("checkKey".into(), "checkKey".into())];
        let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &names)
            .unwrap()
            .with_secrets();
        let bytes = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
            .unwrap()
            .with_secret_grants(&["secret.keep totp.entries".into()])
            .bytes;
        let mut host = world.begin_with_script(Some(bytes));
        host.settle();
        for id in [None, Some("acct-a")] {
            if let Some(id) = id {
                host.sign_in(id);
                assert_eq!(host.account().1, id);
            }
            assert_eq!(
                host.engine().resource("status"),
                Some(&exact_plan::Value::str("kept"))
            );
        }
    }
}

#[cfg(feature = "account-streams")]
#[test]
fn a_socket_takes_only_the_grant_of_the_matching_https_origin() {
    let world = World::local();
    let mut launch = world.launching();
    launch
        .config
        .auth
        .authorization_endpoint
        .push_str("?resource=https%3A%2F%2Ffeed.example%2F");
    launch.config.second_client = Some(("events".into(), "https://feed.example:8443/".into()));
    let mut host = world.launch_with(Startup::Active, launch);
    host.sign_in("acct-a");
    let mount = host.origin.mount();
    let sealed = host.engine().sealed_handle(support::SECRET).unwrap();
    let mut header = |address: &str| {
        let request = crate::view::streams::Request {
            url: address.into(),
            headers: vec![("Authorization".into(), format!("Bearer {sealed}"))],
        };
        let mut value = None;
        let result = host.origin.connect_stream(
            mount,
            &request,
            std::rc::Weak::<fn()>::new(),
            &mut |headers| value = Some(headers[0].1.clone()),
        );
        assert_eq!(value.is_some(), result.is_ok());
        value
    };
    let first = header("https://feed.example/me").unwrap();
    let second = header("https://feed.example:8443/me").unwrap();
    assert_ne!(first, second);
    assert_eq!(header("wss://feed.example/changes"), Some(first));
    assert_eq!(header("wss://feed.example:8443/changes"), Some(second));
    assert_eq!(header("wss://feed.example:8444/changes"), None);
}

#[cfg(feature = "account-sockets")]
#[test]
fn sign_out_during_a_socket_turn_discards_the_unsent_messages() {
    use exact_apple_session::actor_sockets::Transport;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    // Use the subprotocol to find this test's peer. Hold the first send until
    // sign-out finishes, so the second send from the same turn is still queued.
    unsafe extern "C" fn open(
        bytes: *const u8,
        len: usize,
        out: *const c_void,
        event: unsafe extern "C" fn(*const c_void, u8, u16, *const u8, usize),
    ) -> *mut c_void {
        let head = std::str::from_utf8(std::slice::from_raw_parts(bytes, len)).unwrap();
        let (address, auth) = head.split_once('\0').unwrap();
        let mut lines = address.lines();
        let url = url::Url::parse(lines.next().unwrap()).unwrap();
        assert_eq!(lines.next().unwrap(), url.authority());
        let port = lines.next().unwrap();
        let stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        stream.set_read_timeout(Some(BOUND)).unwrap();
        event(out, 0, 0, port.as_ptr(), port.len());
        event(out, 6, 0, std::ptr::null(), 0);
        assert!(auth.starts_with("Bearer "));
        Box::into_raw(Box::new(stream)).cast()
    }

    unsafe extern "C" fn control(handle: *mut c_void, kind: u8, _: u16, _: *const u8, _: usize) {
        let stream = handle.cast::<TcpStream>();
        if kind == 4 {
            drop(Box::from_raw(stream));
            return;
        }
        let _ = (*stream).write_all(&[kind]);
        if kind == 0 {
            let _ = (*stream).read_exact(&mut [0]);
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let world = World::local().with(
        true,
        &[
            (
                "  resource account =",
                "  resource status = visit(draftText) as shape number else empty()\n",
            ),
            ("      if signedIn:", "      text status.toString()\n"),
        ],
    );
    let url = format!("ws://127.0.0.1:{}", world.port);
    let source = r#"
export function visit(draft) {
  if (draft) __exact_turn_host("@actor.open", "URL", "PORT", id => {
    __exact_turn_host("@actor.send", id, "first");
    __exact_turn_host("@actor.send", id, "second");
  });
  return 1;
}
export function __exactLocalPump() { return false; }
"#
    .replace("URL", &url)
    .replace("PORT", &listener.local_addr().unwrap().port().to_string());
    let code = exact_js_ibex_compile::compile_module("app.ts", &source)
        .unwrap()
        .with_fetch_grants(&[format!("net.websocket {url}")]);
    let mut host = world.launch(Startup::Active);
    host.sign_in("acct-a");
    host.origin.app =
        Some(crate::app::App::new(&world.app.envelope, code.bytes, vec!["visit".into()]).unwrap());
    host.origin.sockets = Some(Transport { open, control });
    post(host.engine(), "draft", Some("connect"));
    let seen = host.signal.count();
    host.origin.pump();
    host.wait_after(seen + 1);
    // The handshake and call have both landed. Only the handshake returns
    // to the inbox when another handle holds the login lease.
    let backend = world.backend();
    let lease = backend.lease().unwrap();
    host.origin.pump();
    assert_eq!(host.origin.outstanding(), 1);
    drop(lease);
    host.settle();
    assert_eq!(host.origin.outstanding(), 0);
    listener.set_nonblocking(true).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(BOUND)).unwrap();
    let mut command = [0];
    peer.read_exact(&mut command).unwrap();
    assert_eq!(command, [0]);
    host.press("sign-out");
    assert_eq!(host.account().0, "signed-out");
    peer.write_all(&[1]).unwrap();
    peer.read_exact(&mut command).unwrap();
    assert_eq!(command, [3], "the next command must close the socket");
}

#[cfg(exact_account_display)]
#[no_mangle]
extern "C" fn exact_account_display(id: u64) -> u32 {
    if id == A {
        (15 << 21) | (1 << 28)
    } else {
        6 << 21
    }
}

#[test]
#[cfg(exact_account_display)]
fn saved_account_opening() {
    let mut world = World::local();
    let source = support::source(world.port, true)
        .replace("type Clock =", "type Screen = { orientationType: string, liquidGlassAvailable: bool }\ntype Clock =")
        .replace("  state draftText", "  state seen = \"\"\n  state draftText")
        .replace("  resource account =", "  resource screen = exactViewport() as shape Screen\n  resource account =")
        .replace("  action home:", "  action record(s: string):\n    seen = s\n  action home:")
        .replace("    column gap=8:", "    column gap=8:\n      Saved(value=`${screen.orientationType} ${screen.liquidGlassAvailable}`, record=record)");
    let child = r#"
component Saved(value: string, record: action(string)):
  state first = value
  view:
    button "Read" press=record(first) testId="read"
"#;
    world.app = support::compile_with_strings(world.port, source + child, &[]);
    let mut app = App::launch(&world);
    for login in [false, true] {
        if login {
            app.carrier.pick("acct-a");
            app.press(A, "sign-in");
        }
        for (id, expected) in [
            (A, "landscape-secondary true"),
            (B, "landscape-primary false"),
        ] {
            app.press(id, "read");
            assert_eq!(
                app.engine(id).slot("seen"),
                Some(&exact_plan::Value::str(expected))
            );
        }
    }
}

#[test]
fn window_records_follow_the_mount_and_partition() {
    use crate::view::{exact_account_view_export_nav, exact_account_view_restore_nav};
    use exact_plan::Value;
    let world = World::new().with(
        false,
        &[
            (" as shape Profile else", " && selection != \"\""),
            ("  state draftText", "  state selection = \"\" restore\n"),
            (
                "  action home:",
                "  action select:\n    selection = draftText\n",
            ),
            (
                "        button \"Sign out\"",
                "        button \"Select\" press=select testId=\"select\"\n",
            ),
        ],
    );
    let mut app = App::signed_in(&world, Seed::None);
    let save = |app: &mut App, id, text| unsafe {
        post(app.engine(id), "draft", Some(text));
        app.press(id, "select");
        let view = app.view(id);
        let mut len = 0;
        let ptr = exact_account_view_export_nav(view, &mut len);
        assert!(!ptr.is_null());
        let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
        exact_account_view_free(view);
        bytes
    };
    let a = save(&mut app, A, "A");
    let b = save(&mut app, B, "B");
    let owner = app;
    world.keychain.locked.store(true, SeqCst);
    let mut app = App::launch(&world);
    assert!(app.waiting_for_login());
    world.keychain.locked.store(false, SeqCst);
    app.unlock();
    // The first session still holds the partition.
    assert!(app.origin.refusal().is_some());
    assert_eq!(app.origin.phase(), Some(Phase::Outside));
    assert!(
        app.waiting_for_login(),
        "the record must survive a refused start"
    );
    drop(owner);
    world.let_go();
    app.unlock();
    assert_eq!(app.origin.phase(), Some(Phase::Inside));
    assert!(!app.waiting_for_login());
    let restore = |app: &mut App, id, bytes: &[u8]| unsafe {
        let view = app.view(id);
        let ok = exact_account_view_restore_nav(view, bytes.as_ptr(), bytes.len());
        exact_account_view_free(view);
        ok
    };
    let selections = |app: &mut App| app.each(|e| e.slot("selection").unwrap().clone());
    let seen = app.signal.count();
    assert!(restore(&mut app, B, &b));
    assert_eq!(app.engine(B).turns(0).len(), 1, "keep only the last turn");
    assert!(
        app.signal.count() > seen,
        "pump the restored profile request"
    );
    app.settle();
    assert_eq!(app.profiles(), [Some(String::new()), Some("acct-a".into())]);
    assert_eq!(selections(&mut app), [Value::str(""), Value::str("B")]);
    assert!(restore(&mut app, A, &a));
    assert_eq!(selections(&mut app), [Value::str("A"), Value::str("B")]);
    app.press(A, "sign-out");
    assert!(!restore(&mut app, A, &a));
    app.carrier.pick("acct-b");
    app.press(B, "sign-in");
    assert!(!restore(&mut app, A, &a));
    assert_eq!(selections(&mut app), vec![Value::str(""); 2]);
}

#[test]
fn window_records_after_an_unavailable_keychain() {
    let world = World::local();
    drop(App::signed_in(&world, Seed::None));
    world.let_go();
    for value in world.keychain.items.lock().unwrap().values_mut() {
        value.clear();
    }
    let mut app = App::launch(&world);
    assert_eq!(app.states(), ["unavailable"; 2]);
    let outside = app.views[&A];
    assert!(app.waiting_for_login());
    world.keychain.items.lock().unwrap().clear();
    app.unlock();
    assert_eq!(app.states(), ["signed-out"; 2]);
    assert_ne!(app.views[&A], outside, "replace the waiting view");
    assert!(!app.waiting_for_login());
}

#[cfg(exact_app_library)]
#[test]
fn compiled_replies_follow_their_window_and_login() {
    use exact_app::__private::{Answer, Answering, App as Library, RawTable, Value};
    use exact_app::abi;
    use std::rc::Rc;

    #[derive(Default)]
    struct Echo {
        streams: std::cell::RefCell<Vec<exact_app::Stream<String>>>,
    }

    impl Library for Echo {
        fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<RawTable>) -> Answering {
            let stream = source == "transcript";
            Box::pin(async move {
                let Value::Text(text) = args.into_iter().next().unwrap() else {
                    unreachable!()
                };
                if stream {
                    let out = exact_app::Stream::<String>::open_for_current_call();
                    out.push(text)?;
                    self.streams.borrow_mut().push(out);
                    return Ok(Answer::StreamDone);
                }
                if text == "probe" {
                    let streams = self.streams.borrow();
                    let closed = streams.iter().filter(|s| s.is_closed()).count();
                    return Ok(Answer::Value(Value::Text(closed.to_string())));
                }
                Ok(Answer::Value(Value::Text(text)))
            })
        }
    }

    extern "C" fn echo(_: *const abi::Platform) -> *const abi::Library {
        Box::leak(Box::new(exact_app::__private::library::<Echo>(
            exact_app::__private::exports(&["echo", "transcript"]),
            &[],
        )))
    }

    let world = World::local().with(true, &[
        ("  action typeDraft", r#"  resource caption = echo(draftText) when draftText != "" as shape string else empty()
  resource feed = transcript(draftText) when draftText != "" && draftText != "probe" as shape string else empty()
"#),
        ("        button \"Sign out\"", "        text caption\n        text feed\n"),
    ]);
    let mut app = App::launch(&world);
    let libraries = crate::app_code::AppLibraries::linked(&[echo], "");
    unsafe { app.origin.libraries.install(&libraries).unwrap() };
    let mut late = Vec::new();
    for account in support::ACCOUNTS {
        app.carrier.pick(account);
        app.press(A, "sign-in");
        let captions = [A, B].map(|id| format!("{account}-{id}"));
        for (id, caption) in [A, B].into_iter().zip(&captions) {
            post(app.engine(id), "draft", Some(caption));
        }
        app.turn();
        let mut replies = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while replies.len() < 4 {
            let seen = app.signal.count();
            replies.extend(app.origin.libraries.answers());
            if replies.len() < 4 {
                assert!(Instant::now() < deadline, "only {} replies", replies.len());
                app.signal.after(seen, deadline);
            }
        }
        assert_eq!(replies.len(), 4);
        if account == support::ACCOUNTS[0] {
            late = replies;
            app.press(B, "sign-out");
            continue;
        }
        let door = app.origin.door.as_mut().unwrap();
        for (cap, reply) in late.drain(..) {
            assert_eq!(
                door.deliver(&cap, reply),
                exact_engine_api::Verdict::StaleGeneration
            );
        }
        for (cap, reply) in replies.into_iter().rev() {
            assert_eq!(
                door.deliver(&cap, reply),
                exact_engine_api::Verdict::Accepted
            );
        }
        for (id, caption) in [A, B].into_iter().zip(&captions) {
            assert_eq!(
                app.engine(id).resource("caption").unwrap().as_str(),
                Some(caption.as_str())
            );
            assert!(app.engine(id).failed_resources().iter().any(|(name, reason)| {
                name == "feed" && reason == "Streams of compiled code do not reach an account collection yet. Return one value from `transcript` or stream from a TypeScript dataActor."
            }), "{:?}", app.engine(id).failed_resources());
        }
        // The next call on the library thread sees both stream cancellations.
        post(app.engine(A), "draft", Some("probe"));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let seen = app.signal.count();
            app.turn();
            if app.engine(A).engine().resource_is_current("caption") {
                assert_eq!(
                    app.engine(A).resource("caption").unwrap().as_str(),
                    Some("2")
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the library did not answer the probe"
            );
            app.signal.after(seen, deadline);
        }
    }
}

#[cfg(exact_app_library)]
#[test]
fn compiled_calls_retire_with_their_window_or_ticket() {
    use exact_app::__private::{Answer, Answering, App as Library, RawTable, Value};
    use exact_app::abi;

    #[derive(Default)]
    struct Held {
        started: std::cell::Cell<u32>,
        pending: std::rc::Rc<()>,
    }
    impl Library for Held {
        fn call(self: std::rc::Rc<Self>, _: &str, args: Vec<Value>, _: Vec<RawTable>) -> Answering {
            self.started.set(self.started.get() + 1);
            Box::pin(async move {
                if matches!(&args[0], Value::Text(s) if s == "wait") {
                    let _held = self.pending.clone();
                    return std::future::pending().await;
                }
                let pending = std::rc::Rc::strong_count(&self.pending) - 1;
                let counts = format!("{} started, {pending} pending", self.started.get());
                Ok(Answer::Value(Value::Text(counts)))
            })
        }
    }
    extern "C" fn held(_: *const abi::Platform) -> *const abi::Library {
        Box::leak(Box::new(exact_app::__private::library::<Held>(
            exact_app::__private::exports(&["caption"]),
            &[],
        )))
    }

    let world = World::local().with(true, &[
        ("  action typeDraft", r#"  resource preview = caption(draftText) when draftText != "" as shape string else empty()
"#),
        ("        button \"Sign out\"", "        text preview\n"),
    ]);
    let mut app = App::launch(&world);
    let ready = Arc::new(Signal::default());
    let signal = ready.clone();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || signal.ring());
    app.origin.libraries = crate::app_code::Libraries::new(wake.clone());
    let libraries = crate::app_code::AppLibraries::linked(&[held], "");
    unsafe { app.origin.libraries.install(&libraries).unwrap() };
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    post(app.engine(A), "draft", Some("wait"));
    post(app.engine(A), "draft", Some(""));
    app.turn();
    assert_eq!(app.origin.libraries.active(), 0);

    for id in [A, B] {
        post(app.engine(id), "draft", Some("wait"));
    }
    app.turn();
    assert_eq!(app.origin.libraries.active(), 2);
    app.close(A);
    assert_eq!(app.origin.libraries.active(), 1);
    post(app.engine(B), "draft", Some(""));
    app.turn();
    assert_eq!(app.origin.libraries.active(), 0);

    let reply = |app: &mut App, draft| {
        let seen = ready.count();
        post(app.engine(B), "draft", Some(draft));
        app.turn();
        ready.after(seen, Instant::now() + Duration::from_secs(10));
        assert!(ready.count() > seen);
    };
    reply(&mut app, "probe");
    app.turn();
    assert_eq!(
        app.engine(B).resource("preview").unwrap().as_str(),
        Some("3 started, 0 pending")
    );

    reply(&mut app, "answer");
    let stale = app.origin.stale();
    app.close(B);
    assert_eq!(app.origin.stale(), stale + 1);
}
