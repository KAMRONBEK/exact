//! The HTTP requests of an app with a local collection. Its Swift carrier is the one of any
//! session; these entries reach the collection's view as `transport/carrier.rs` reaches a session.
use super::*;
use exact_apple_session::{running_ms, CarrierRequest, BODY_CEILING};
use exact_engine_api::{Reply, Work};
use exact_engine_origin::Capability;
use exact_loader::{faults::Faults, Exchange, Loader};

pub(super) struct Requests {
    loader: Loader<Capability>,
    /// What the loader started and aborted since the last poll.
    wire: Faults,
    /// Saved answers of `keep` resources, for the launch to open with.
    pub(super) kept: Vec<u8>,
    zero: f64,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            loader: Loader::new(BODY_CEILING),
            wire: Faults::default(),
            kept: Vec::new(),
            zero: running_ms(),
        }
    }
}

impl Requests {
    /// The cache of answers ages by this clock.
    fn now(&self) -> u64 {
        (running_ms() - self.zero) as u64
    }

    fn pump(&mut self, engine: &mut ViewEngine) -> Vec<(Exchange, Verdict)> {
        let now = self.now();
        self.loader.pump(engine, &mut self.wire, now)
    }

    fn deliver(&mut self, engine: &mut ViewEngine, exchange: &Exchange, reply: Reply) -> Verdict {
        self.pump(engine);
        let queued = self.loader.complete(exchange, reply, self.now());
        if queued != Verdict::Queued {
            return queued;
        }
        let ticket = exchange.info().ticket;
        let mut answered = self.pump(engine).into_iter();
        answered
            .find(|(x, _)| x.info().ticket == ticket)
            .map_or(Verdict::Ended, |(_, verdict)| verdict)
    }
}

impl Presentation {
    /// A reply or a cached answer can write rows, which the collection then owes its store.
    fn requested<T>(&mut self, run: impl FnOnce(&mut Requests, &mut ViewEngine) -> T) -> T {
        let result = run(&mut self.requests, &mut self.started.engine.0);
        self.post_released();
        self.prune();
        result
    }
}

type Start = extern "C" fn(*mut c_void, *mut c_void, u32);
type Abort = extern "C" fn(*mut c_void, u64);

#[cfg(feature = "header-secrets")]
entry!(exact_origin_kept_write(s, request: *const c_void) -> bool {
    let request = &*request.cast::<CarrierRequest<Work<Exchange>>>();
    matches!(s.requests.loader.asker(&request.1.capability), Some(Capability::Engine(asker)) if asker.is_kept_mutation())
});

// Borrowed only on the owner turn, before polling starts.
#[cfg(feature = "header-secrets")]
entry!(exact_origin_header_seal(s, len: *mut usize) -> *const u8 {
    let seal = s.started.engine.0.account_seal().unwrap_or_default();
    *len = seal.len();
    seal.as_ptr()
});

// `start` takes ownership of each request; `abort` borrows a ticket.
entry!(exact_carrier_poll(s, context: *mut c_void, start: Start, abort: Abort) -> () {
    s.requested(|requests, engine| requests.pump(engine));
    for exchange in s.requests.wire.take_aborted() {
        abort(context, exchange.info().ticket);
    }
    for work in s.requests.wire.take_started() {
        let asker = s.requests.loader.asker(&work.capability);
        let (picture, limit) = match asker {
            Some(Capability::Engine(asker)) => (
                asker.picture.clone(),
                s.started.engine.0.engine().request_limit(asker),
            ),
            _ => (None, None),
        };
        let request = Box::new(CarrierRequest(picture, work));
        start(context, Box::into_raw(request).cast(), limit.unwrap_or(0));
    }
});

// `request` is live and `reply` transfers ownership.
entry!(exact_carrier_deliver(s, request: *const c_void, reply: *mut c_void, len: *mut usize) -> *const u8 {
    let request = &*request.cast::<CarrierRequest<Work<Exchange>>>();
    let reply = *Box::from_raw(reply.cast::<Reply>());
    let verdict = s.requested(|requests, engine| requests.deliver(engine, &request.1.capability, reply));
    s.output = format!("{verdict:?}").into_bytes();
    *len = s.output.len();
    s.output.as_ptr()
});

// A collection opens with its own clock and wall time. Keep the answers for that entry, and
// report that nothing is open yet.
entry!(exact_carrier_open_kept(s, _url: *const u8, _url_len: usize, kept: *const u8, kept_len: usize) -> bool {
    if !kept.is_null() {
        s.requests.kept = slice::from_raw_parts(kept, kept_len).to_vec();
    }
    false
});

// The host frees the bytes with `exact_carrier_free_bytes`.
entry!(exact_carrier_take_kept(s, len: *mut usize) -> *const u8 {
    let Some(bytes) = s.started.engine.0.take_kept() else {
        *len = 0;
        return ptr::null();
    };
    *len = bytes.len();
    Box::into_raw(bytes.into_boxed_slice()).cast()
});

#[cfg(all(feature = "header-secrets", target_os = "macos"))]
mod headers {
    #[cfg(not(test))]
    use exact_apple_keychain::Security;
    use exact_apple_keychain::{HeaderReader, KeptStore};
    use std::ffi::{c_char, CStr};
    use std::ptr;
    #[cfg(test)]
    use tests::Security;

    struct SendHeaders {
        reader: HeaderReader<Security>,
        value: String,
    }

    // Swift lends the bundle identifier and owns the result until close.
    #[no_mangle]
    unsafe extern "C" fn exact_header_open(app: *const c_char) -> *mut SendHeaders {
        if app.is_null() {
            return ptr::null_mut();
        }
        let Ok(app) = CStr::from_ptr(app).to_str() else {
            return ptr::null_mut();
        };
        #[cfg(not(test))]
        let store = KeptStore::for_app(Security, app);
        #[cfg(test)]
        let store = KeptStore::in_directory(
            Security(app.into()),
            "example.rooms",
            std::path::Path::new(app),
        );
        let Ok(reader) = store.and_then(KeptStore::headers) else {
            return ptr::null_mut();
        };
        Box::into_raw(Box::new(SendHeaders {
            reader,
            value: String::new(),
        }))
    }

    // A live send lends its value until the next read or close. A null result
    // with length zero means absent, with length one means unavailable.
    #[no_mangle]
    unsafe extern "C" fn exact_header_read(
        send: &mut SendHeaders,
        name: *const c_char,
        len: &mut usize,
    ) -> *const u8 {
        *len = 1;
        if name.is_null() {
            return ptr::null();
        }
        let Ok(name) = CStr::from_ptr(name).to_str() else {
            return ptr::null();
        };
        let Ok(value) = send.reader.read(name) else {
            return ptr::null();
        };
        *len = 0;
        let Some(value) = value else {
            return ptr::null();
        };
        send.value = value;
        *len = send.value.len();
        send.value.as_ptr()
    }

    #[no_mangle]
    unsafe extern "C" fn exact_header_close(send: *mut SendHeaders) {
        if !send.is_null() {
            drop(Box::from_raw(send));
        }
    }

    #[cfg(test)]
    pub(super) fn lookup(dir: &std::path::Path) -> Option<String> {
        let path = std::ffi::CString::new(dir.to_str().unwrap()).unwrap();
        unsafe {
            let reader = exact_header_open(path.as_ptr());
            assert!(!reader.is_null());
            let mut len = 0;
            let value = exact_header_read(&mut *reader, c"chat.session".as_ptr(), &mut len);
            let answer = if value.is_null() {
                assert_eq!(len, 0);
                None
            } else {
                Some(
                    std::str::from_utf8(std::slice::from_raw_parts(value, len))
                        .unwrap()
                        .to_owned(),
                )
            };
            exact_header_close(reader);
            answer
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use exact_apple_keychain::{Item, SecOps};
        use std::ffi::CString;

        pub(super) struct Security(pub(super) std::path::PathBuf);
        impl SecOps for Security {
            fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
                if item.account == "chat.session" {
                    return std::fs::read(self.0.join(item.account))
                        .map_err(|_| exact_apple_keychain::ITEM_NOT_FOUND);
                }
                Ok(item.account.as_bytes().to_vec())
            }
            fn add(&self, _: Item, _: &[u8]) -> Result<(), i32> {
                unreachable!()
            }
            fn update(&self, _: Item, _: &[u8]) -> Result<(), i32> {
                unreachable!()
            }
            fn delete(&self, _: Item) -> Result<(), i32> {
                unreachable!()
            }
        }

        #[test]
        fn header_reader_lends_each_value_until_the_next_read_and_releases_the_lease() {
            let dir = tempfile::tempdir().unwrap();
            let path = CString::new(dir.path().to_str().unwrap()).unwrap();
            unsafe {
                assert!(exact_header_open(ptr::null()).is_null());
                exact_header_close(ptr::null_mut());
                let send = exact_header_open(path.as_ptr());
                assert!(!send.is_null());
                let mut len = 0;
                assert!(exact_header_read(&mut *send, ptr::null(), &mut len).is_null());
                assert_eq!(len, 1);
                for name in [c"first", c"second"] {
                    let mut len = 0;
                    let bytes = exact_header_read(&mut *send, name.as_ptr(), &mut len);
                    assert!(!bytes.is_null());
                    assert_eq!(std::slice::from_raw_parts(bytes, len), name.to_bytes());
                }
                exact_header_close(send);
                let next = exact_header_open(path.as_ptr());
                assert!(!next.is_null());
                exact_header_close(next);
            }
        }
    }
}

#[cfg(all(test, feature = "header-secrets", not(feature = "startup-probe")))]
mod carrier_tests {
    use super::*;
    use crate::startup_tests::{clock_fixture, listing, started_with, CLOCK_FIXTURE};

    fn source() -> String {
        CLOCK_FIXTURE.replace("order (updatedAt desc)", "order (id)").replace("component App:", r#"source profile() -> string:
  url "https://chat.example.com/me"
  header "Authorization" "Bearer {secret:chat.session}"
component App:
  resource me = profile() as shape string else empty()
  derive offline = match failure(me) { case some(why) => why.code == "offline", case none => false }"#)
    }

    #[test]
    fn changed_header_origin_needs_another_executable() {
        let app = clock_fixture(&source());
        let mut registry = listing();
        registry.select_account_requests();
        let check = |url: &str| {
            let update = clock_fixture(&source().replace("chat.example.com", url));
            crate::accepts_update(
                crate::Product::for_plan(&app.plan, registry),
                &app.envelope,
                &update.envelope,
            )
        };
        check("chat.example.com").unwrap();
        assert!(check("other.example.com").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn kept_message_waits_for_its_owner_and_a_fresh_secret() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        extern "C" fn start(context: *mut c_void, request: *mut c_void, _: u32) {
            unsafe { (*context.cast::<Vec<*mut c_void>>()).push(request) }
        }
        extern "C" fn abort(_: *mut c_void, _: u64) {}
        let source = CLOCK_FIXTURE
            .replace("order (updatedAt desc)", "order (id)")
            .replace(
                "component App:",
                r#"source postMessage() -> string:
  url "https://chat.example.com/messages/{operation}"
  method "POST"
  header "Authorization" "Bearer {secret:chat.session}"
component App:
  state userId = "first"
  state draft = ""
  mutation sent as shape string
    keep 5m for some(userId)
  action submit(value: string):
    draft = value
    send sent = postMessage()
  action login(value: string):
    userId = value"#,
            )
            .replace(
                "      button",
                r#"      input aria-label="Message" value=draft input=submit testId="draft"
      input aria-label="User" value=userId input=login testId="login"
      button"#,
            );
        let app = clock_fixture(&source);
        let store = tempfile::tempdir().unwrap();
        let shared = exact_core_engine::ExactApp::new(app.plan.plan().clone());
        shared.set_kept_folder(store.path().join("writes"));
        let (refused, _) = started_with(
            |e, p, s, pl, v, si, w, r| {
                crate::start_with_registry(e, p, s, pl, v, si, w, move || r().as_flat())
            },
            &app.envelope,
            || {
                let mut registry = listing();
                registry.select_account_requests();
                registry
            },
            |live| unsafe {
                let raw = Presentation::new(live);
                let engine = || (&mut *raw.cast::<Presentation>()).shown().unwrap();
                let (wake, wakes) = mpsc::channel();
                engine().engine_mut().attach_app(shared, true, move || {
                    let _ = wake.send(());
                });
                engine().engine_mut().set_kept_epoch(1_800_000_000_000);
                assert!(exact_origin_view_open(raw, b"/".as_ptr(), 1));
                let poll = || {
                    let mut work = Vec::<*mut c_void>::new();
                    let end = Instant::now() + Duration::from_secs(10);
                    loop {
                        while let Some(frame) = engine().take_revision().unwrap() {
                            let h = frame.header;
                            assert_eq!(
                                engine().acknowledge(Acknowledgement::new(
                                    h.session,
                                    h.revision,
                                    h.generation
                                )),
                                Verdict::Accepted
                            );
                        }
                        exact_carrier_poll(raw, ptr::addr_of_mut!(work).cast(), start, abort);
                        if !engine().engine().kept_storage_waits() {
                            break;
                        }
                        wakes
                            .recv_timeout(end.saturating_duration_since(Instant::now()))
                            .unwrap();
                    }
                    work
                };
                let mut sent = Vec::new();
                let keychain = tempfile::tempdir().unwrap();
                let mut attempt = || {
                    let work = poll();
                    assert_eq!(work.len(), 1);
                    let raw_request = work[0];
                    let request =
                        Box::from_raw(raw_request.cast::<CarrierRequest<Work<Exchange>>>());
                    let handle = engine().sealed_handle("chat.session").unwrap();
                    let (_, header) = request
                        .1
                        .headers
                        .iter()
                        .find(|(_, v)| v.contains(&handle))
                        .unwrap();
                    let reply = if let Some(value) = headers::lookup(keychain.path()) {
                        sent.push(header.replace(&handle, &value));
                        Reply::Response {
                            status: 200,
                            headers: vec![],
                            body: br#""ok""#.to_vec(),
                        }
                    } else {
                        assert!(exact_origin_kept_write(raw, raw_request));
                        Reply::Failed {
                            kind: exact_engine_api::FailureKind::Unsent,
                            message: "is absent".into(),
                        }
                    };
                    exact_carrier_deliver(
                        raw,
                        raw_request,
                        Box::into_raw(Box::new(reply)).cast(),
                        &mut 0,
                    );
                    request.1.url.clone()
                };
                assert!(poll().is_empty());
                engine().type_from_host("draft", "hello".into()).unwrap();
                let url = attempt();
                assert!(poll().is_empty());
                engine().type_from_host("login", "second".into()).unwrap();
                std::fs::write(keychain.path().join("chat.session"), "other-user").unwrap();
                engine().engine_mut().set_kept_epoch(1_800_000_010_000);
                assert!(poll().is_empty());
                std::fs::write(keychain.path().join("chat.session"), "renewed").unwrap();
                engine().type_from_host("login", "first".into()).unwrap();
                engine().engine_mut().set_kept_epoch(1_800_000_020_000);
                assert_eq!(attempt(), url);
                assert!(poll().is_empty());
                assert_eq!(sent, ["Bearer renewed"]);
                exact_origin_view_free(raw);
            },
        );
        assert!(refused.is_none(), "{refused:?}");
    }

    #[test]
    fn a_sealed_resource_keeps_an_offline_failure() {
        extern "C" fn start(context: *mut c_void, request: *mut c_void, _: u32) {
            unsafe {
                *context.cast::<*mut c_void>() = request;
            }
        }
        let app = clock_fixture(&source());
        let (refused, _) = started_with(
            |e, p, s, pl, v, si, w, r| {
                crate::start_with_registry(e, p, s, pl, v, si, w, move || r().as_flat())
            },
            &app.envelope,
            || {
                let mut registry = listing();
                registry.select_account_requests();
                registry
            },
            |live| unsafe {
                let raw = Presentation::new(live);
                assert!(exact_origin_view_open(raw, b"/".as_ptr(), 1));
                let mut len = 0;
                let seal = exact_origin_header_seal(raw, &mut len);
                assert_eq!(len, 32);
                let seal = std::str::from_utf8(slice::from_raw_parts(seal, len))
                    .unwrap()
                    .to_string();
                let mut work: *mut c_void = ptr::null_mut();
                extern "C" fn abort(_: *mut c_void, _: u64) {}
                exact_carrier_poll(raw, ptr::addr_of_mut!(work).cast(), start, abort);
                assert!(!work.is_null());
                let request = &*work.cast::<CarrierRequest<Work<Exchange>>>();
                assert!(request.1.headers.iter().any(|(_, v)| v.contains(&seal)));
                assert!(!exact_origin_kept_write(raw, work));
                let reply = Reply::Failed {
                    kind: exact_engine_api::FailureKind::Unsent,
                    message: "offline".into(),
                };
                exact_carrier_deliver(raw, work, Box::into_raw(Box::new(reply)).cast(), &mut len);
                assert_eq!(
                    (&mut *raw.cast::<Presentation>())
                        .shown()
                        .unwrap()
                        .derive("offline"),
                    Some(&exact_plan::Value::Bool(true))
                );
                drop(Box::from_raw(work.cast::<CarrierRequest<Work<Exchange>>>()));
                exact_origin_view_free(raw);
            },
        );
        assert!(refused.is_none(), "{refused:?}");
    }

    #[test]
    fn each_lookup_reaches_the_carrier_even_with_a_fresh_answer() {
        let source = source()
            .replace("profile() ->", "profile(room: string) ->")
            .replace("/me", "/me/{room}")
            .replace("  resource me = profile()", r#"  state room = "one"
  action change(value: string):
    room = value
  resource peer = profile(room) as shape string else empty()
  resource me = profile(room)"#)
            .replace("      button", "      input aria-label=\"Room\" value=room input=change testId=\"room\"\n      button");
        let mut engine = crate::startup_tests::clock_engine(&clock_fixture(&source));
        engine.open("/").unwrap();
        let mut requests = Requests::default();
        for room in ["one", "two", "one"] {
            while let Some(frame) = engine.take_revision().unwrap() {
                let h = frame.header;
                assert_eq!(
                    engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
                    Verdict::Accepted
                );
            }
            if engine.slot("room").unwrap().as_str() != Some(room) {
                engine.type_from_host("room", room.into()).unwrap();
            }
            requests.pump(&mut engine);
            let work = requests.wire.take_started();
            assert_eq!(work.len(), 2, "each resource needs its own send for {room}");
            for request in work {
                assert!(request.url.ends_with(room));
                requests.deliver(
                    &mut engine,
                    &request.capability,
                    Reply::Response {
                        status: 200,
                        headers: vec![("cache-control".into(), "max-age=300".into())],
                        body: br#""answer""#.to_vec(),
                    },
                );
            }
        }
    }
}
