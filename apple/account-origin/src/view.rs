//! The session view's entries for an account product (LLP 1172.009 E15). `Links.swift` names
//! these for the session's own (`exact_session_take = exact_account_view_take`, …), every
//! entry the session view, its fields and its scroll reports call, so the view presents the
//! door's shown engine through the revision applier every product uses and no entry of
//! another origin's view ever reads this one. A view is made for one mount: once the door
//! shows another engine, every entry of the old view is refused and changes nothing, so a
//! draft typed under one login never reaches another's engine. An entry that runs the engine
//! asks the host to pump, which carries what it released, and forgets the turns it recorded.
use crate::{host::AccountOrigin, windows::Shows};
use exact_apple_session::identifiers::{self, Cursor, Receive};
#[cfg(any(exact_range_frames, not(exact_core_product)))]
use exact_apple_session::{range_reader, ReadRange};
use exact_auth_door::{AccountEngine as ViewEngine, Many};
#[cfg(exact_native)]
use exact_engine_api::ShownInputs;
use exact_engine_api::{Engine, Event, Verdict, Viewport};
use exact_scene::{Acknowledgement, Target};
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    slice,
};

/// What a view reaches of its origin.
pub(crate) trait Shown {
    #[cfg(all(exact_app_library, exact_app_streams))]
    fn library_streams(&mut self, mount: u64, flush: bool) -> bool;
    #[cfg(feature = "account-modules")]
    fn modules(&mut self, mount: u64) -> Option<&mut dyn crate::modules::Modules>;
    #[cfg(feature = "account-streams")]
    fn connect(
        &mut self,
        mount: u64,
        request: &streams::Request,
        stop: std::rc::Weak<dyn Fn()>,
        open: &mut dyn FnMut(Vec<(String, String)>),
    ) -> Result<(), exact_auth_door::Unopened>;
    #[cfg(any(test, exact_restoration_state, feature = "account-streams"))]
    fn inside(&self) -> bool;
    #[cfg(any(test, exact_restoration_state))]
    fn waiting_for_login(&self) -> bool;
    fn engine_for(&mut self, mount: u64) -> Result<&mut ViewEngine, String>;
    /// Ask the host to pump.
    fn woke(&self);
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Shows> Shown
    for AccountOrigin<B, D, W>
{
    #[cfg(all(exact_app_library, exact_app_streams))]
    fn library_streams(&mut self, mount: u64, flush: bool) -> bool {
        let Ok(engine) = self.engine_for(mount) else {
            return false;
        };
        let window = engine.engine().session();
        self.compiled_frame(window, flush)
    }

    #[cfg(feature = "account-modules")]
    fn modules(&mut self, mount: u64) -> Option<&mut dyn crate::modules::Modules> {
        self.engine_for(mount).ok()?;
        Some(self)
    }

    fn engine_for(&mut self, mount: u64) -> Result<&mut ViewEngine, String> {
        AccountOrigin::engine_for(self, mount)
    }

    #[cfg(any(test, exact_restoration_state, feature = "account-streams"))]
    fn inside(&self) -> bool {
        AccountOrigin::inside(self)
    }

    #[cfg(any(test, exact_restoration_state))]
    fn waiting_for_login(&self) -> bool {
        AccountOrigin::waiting_for_login(self)
    }

    #[cfg(feature = "account-streams")]
    fn connect(
        &mut self,
        mount: u64,
        request: &streams::Request,
        stop: std::rc::Weak<dyn Fn()>,
        open: &mut dyn FnMut(Vec<(String, String)>),
    ) -> Result<(), exact_auth_door::Unopened> {
        self.connect_stream(mount, request, stop, open)
    }

    fn woke(&self) {
        self.wake();
    }
}

/// One session view's handle on its origin, for the mount it was made for. The pointer comes
/// from the origin's own allocation, never from a borrow of it, so no later borrow of the
/// origin by another entry invalidates it.
pub(crate) struct View {
    origin: NonNull<dyn Shown>,
    mount: u64,
    error: String,
    output: Vec<u8>,
    #[cfg(all(feature = "account-modules", exact_host_appkit))]
    input_tickets: exact_apple_session::app_modules::InputTickets,
    #[cfg(feature = "windows")]
    window: exact_apple_session::window::WindowIo,
    /// The host's clock reading where the engine's session clock reads zero.
    base: f64,
    #[cfg(feature = "account-streams")]
    streams: streams::Streams,
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountOrigin<B, D> {
    /// A handle for a session view of the engine `origin` shows now, which the view frees
    /// with `exact_account_view_free`.
    ///
    /// # Safety
    /// `origin` is live, and outlives every view made from it.
    pub unsafe fn view(origin: NonNull<Self>) -> *mut c_void {
        View::of(origin, origin.as_ref().mount())
    }
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountOrigin<B, D, Many> {
    /// [`AccountOrigin::view`] of the engine that window `id` shows now.
    ///
    /// # Safety
    /// `origin` is live, and outlives every view made from it.
    pub unsafe fn view_in(origin: NonNull<Self>, id: u64) -> *mut c_void {
        View::of(origin, origin.as_ref().mount_in(id))
    }
}

impl View {
    fn of(origin: NonNull<dyn Shown>, mount: u64) -> *mut c_void {
        let view = Self {
            origin,
            mount,
            error: String::new(),
            output: Vec::new(),
            #[cfg(all(feature = "account-modules", exact_host_appkit))]
            input_tickets: Default::default(),
            #[cfg(feature = "windows")]
            window: Default::default(),
            base: 0.,
            #[cfg(feature = "account-streams")]
            streams: Default::default(),
        };
        Box::into_raw(Box::new(view)).cast()
    }

    fn origin(&mut self) -> &mut dyn Shown {
        // SAFETY: the host frees every view before its origin, and calls each entry on the
        // pumping thread, so no other borrow of the origin is live during one.
        unsafe { self.origin.as_mut() }
    }

    #[cfg(any(test, exact_restoration_state))]
    fn can_save_window(&mut self) -> bool {
        self.origin().inside()
    }

    fn shown(&mut self) -> Result<&mut ViewEngine, String> {
        let mount = self.mount;
        self.origin().engine_for(mount)
    }

    /// Run `f` on the view's engine, keeping its refusal for `exact_account_view_error`.
    fn call<T>(&mut self, f: impl FnOnce(&mut ViewEngine) -> Result<T, String>) -> Option<T> {
        let result = self.shown().and_then(f);
        self.remember(result)
    }

    fn scrolled(&mut self, record: exact_engine_api::Observation, value: Vec<u8>) -> bool {
        let remedy = "check the displayed scroll target";
        let event = Event::Observed { record, value };
        self.verdict(remedy, |e| e.post(event), &[Verdict::Queued]) && self.run()
    }

    /// Run the engine, forget the turns it recorded, and ask the host to pump what it
    /// released.
    fn run(&mut self) -> bool {
        let ran = self.run_engine();
        if ran {
            self.post_released();
        }
        ran
    }

    fn post_released(&mut self) {
        self.origin().woke();
    }

    /// Forget every turn the engine recorded: the host reads none back.
    fn prune(&mut self) {
        #[cfg(all(feature = "account-modules", exact_host_appkit))]
        let mut tickets = std::mem::take(&mut self.input_tickets);
        let _ = self.call(|engine| {
            #[cfg(all(feature = "account-modules", exact_host_appkit))]
            tickets.record(engine.engine());
            engine.forget_turns(engine.next_turn_index());
            Ok(())
        });
        #[cfg(all(feature = "account-modules", exact_host_appkit))]
        {
            self.input_tickets = tickets;
        }
    }

    fn input(&mut self, target: Target, input: Event) -> bool {
        let Target {
            revision,
            generation,
            ..
        } = target;
        self.verdict(
            "post input against its displayed target",
            |engine| {
                // The engine takes a control's event only with the identity of its session.
                #[cfg(exact_native)]
                return {
                    let identity = engine.shown_identity();
                    engine.post_shown(identity, revision, generation, input)
                };
                #[cfg(not(exact_native))]
                engine.post(Event::Shown {
                    revision,
                    generation,
                    input: Box::new(input),
                })
            },
            &[Verdict::Queued],
        )
    }
}

macro_rules! entry {
    ($origin:ident | $account:ident $args:tt -> $out:ty $body:block) => {
        entry!($account $args -> $out $body);
    };
    ($name:ident($view:ident $(, $argument:ident : $type:ty)*) -> $out:ty $body:block) => {
        /// # Safety
        /// The applier calls on main with a live, exclusive view and readable inputs.
        #[no_mangle]
        pub unsafe extern "C" fn $name(raw: *mut c_void, $($argument: $type),*) -> $out {
            let $view = &mut *raw.cast::<View>();
            $body
        }
    };
}

#[cfg(feature = "account-streams")]
pub(crate) mod streams;
#[cfg(feature = "account-streams")]
pub use streams::*;

include!("../../src/origin_view.rs");

#[cfg(feature = "account-modules")]
pub(crate) mod modules {
    use super::*;
    use crate::modules::{Modules, Operation};
    use exact_apple_session::app_modules::{Cancel, Receive};

    impl View {
        fn modules(&mut self) -> Option<&mut dyn Modules> {
            let mount = self.mount;
            self.origin().modules(mount)
        }
    }

    entry!(exact_account_view_registration(v, len: &mut usize) -> *const u8 {
        // A null pointer asks the host to retry at the door's deadline. An
        // empty slice refuses the call and all actions queued for it.
        v.output = match v.modules().map(|m| m.registration()) {
            Some(Ok(login)) => login.into_bytes(),
            Some(Err(exact_auth_door::Unheld::Busy)) => {
                *len = 0;
                return ptr::null();
            }
            _ => Vec::new(),
        };
        *len = v.output.len();
        v.output.as_ptr()
    });

    entry!(exact_origin_modules_take(v, owner: *mut c_void, _activated: bool, receive: Receive, cancel: Cancel) -> () {
        // UIKit shows the answer of a press beside its element, which the door does not keep.
        #[cfg(exact_host_appkit)]
        let tickets = v.input_tickets.take(_activated, false);
        #[cfg(not(exact_host_appkit))]
        let tickets = [];
        let mount = v.mount;
        if let Some(m) = v.modules() {
            for notice in m.take(mount, &tickets) {
                notice.send(owner, receive, cancel);
            }
        }
    });

    entry!(exact_origin_modules_live(v, ticket: u64) -> bool {
        v.modules().is_some_and(|m| m.perform(ticket, Operation::Live))
    });

    entry!(exact_origin_modules_issuer(v, ticket: u64, len: &mut usize) -> *const u8 {
        let name = v.modules().and_then(|m| m.issuer(ticket)).unwrap_or_default();
        v.output = name.as_bytes().to_vec();
        *len = v.output.len();
        v.output.as_ptr()
    });

    #[cfg(not(exact_host_appkit))]
    entry!(exact_origin_modules_retire(v, ticket: u64) -> bool {
        v.modules().is_some_and(|m| m.perform(ticket, Operation::Retire))
    });

    entry!(exact_origin_modules_publish(v, ticket: u64, bytes: *const u8, len: usize, take: &mut bool) -> bool {
        *take = !bytes.is_null() && v.modules().is_some_and(|m| m.perform(ticket, Operation::Sample(slice::from_raw_parts(bytes, len))));
        *take
    });

    entry!(exact_origin_modules_reply(v, ticket: u64, success: bool, bytes: *const u8, len: usize) -> bool {
        let body = if bytes.is_null() { &[] } else { slice::from_raw_parts(bytes, len) };
        v.modules().is_some_and(|m| m.perform(ticket, Operation::Reply(success, body)))
    });
}

#[cfg(any(test, exact_restoration_state))]
entry!(exact_account_view_waiting_for_login(v) -> bool {
    v.origin().waiting_for_login()
});

measured_entries!("exact_account_view_");

#[cfg(exact_canvas_images)]
entry!(exact_account_view_image_sizes(v, records: *const exact_scene::NaturalImageSize, n: usize, arena: *const u8, len: usize) -> bool {
    let result = exact_apple_session::decode_image_sizes(records, n, arena, len);
    let Some(sizes) = v.remember(result) else {
        return false;
    };
    let ok = v.verdict("report sizes for the shown image", |engine| engine.image_sizes(&sizes),
        &[Verdict::Accepted, Verdict::Idle, Verdict::Dropped]);
    v.prune();
    if ok {
        v.origin().woke();
    }
    ok
});

entry!(exact_account_view_open(v, url: *const u8, len: usize) -> bool {
    let opened = v.call(|engine| {
        let url = location(url, len)?;
        engine
            .open(&url)
            .map_err(|e| format!("unknown location {url}: {e:?}; open exact3:///"))
    });
    // A route may ask for something as it opens.
    v.origin().woke();
    opened.is_some()
});

entry!(exact_account_view_live_clock(v, now: extern "C" fn() -> f64) -> bool {
    // The door opened the engine: the host's reading now is where its clock reads its own.
    let start = v
        .call(|engine| Ok(engine.is_open().then(|| engine.now_ms())))
        .flatten();
    let base = now() - start.unwrap_or(0.);
    v.base = base;
    let clock = move || now() - base;
    let remedy = "lend the clock to an open account session";
    v.verdict(remedy, |engine| engine.live_clock(Box::new(clock)), &[Verdict::Accepted])
});

entry!(exact_account_view_clock_origin(view) -> f64 { view.base });

entry!(exact_account_view_deadline(v, now: f64, at: *mut f64, leeway: *mut f64) -> bool {
    let due = v.call(|engine| {
        if !engine.is_open() {
            return Err("no session is open".into());
        }
        Ok(engine.timer_deadline())
    });
    let Some((due, tolerance)) = due.flatten() else {
        return false;
    };
    let when = v.base + due;
    let wait = (when - now).max(0.);
    (*at, *leeway) = (when, tolerance.max(wait / 10.));
    true
});

entry!(exact_account_view_wake(v, now: f64) -> bool {
    let cutoff = now - v.base;
    let due = v.call(|engine| {
        Ok(engine
            .is_open()
            .then(|| engine.timer_deadline().map(|(due, _)| due))
            .flatten())
    });
    if !due.flatten().is_some_and(|due| due <= cutoff) {
        return true;
    }
    let accepted = [Verdict::Accepted, Verdict::Idle];
    let ran = v.verdict("advance the clock to the wake", |e| e.clock_to(cutoff), &accepted);
    if ran {
        v.origin().woke();
    }
    ran
});

#[cfg(exact_frame_counts)]
entry!(exact_account_view_frame_counts(v, counts: *const exact_apple_session::FrameCounts) -> bool {
    v.call(|engine| engine.attach_frame_counts((*counts).clone())).is_some()
});

#[cfg(exact_wall_clock)]
entry!(exact_account_view_refresh_wall_clock(v, clock_changed: bool) -> i32 {
    let mut ran = false;
    let changed = v.call(|engine| {
        let before = engine.next_turn_index();
        let mut sample = Ok(false);
        engine.measured(|core| {
            // Pair both clock readings after measured has drained pending input.
            sample = if clock_changed {
                core.refresh_wall_clock()
            } else {
                core.refresh_place()
            };
            match sample {
                Ok(true) => Verdict::Accepted,
                Ok(false) => Verdict::Idle,
                Err(_) => Verdict::CommitRefused,
            }
        });
        // A refused sample can follow input that measured already committed.
        ran = engine.next_turn_index() != before;
        sample.map_err(Into::into)
    });
    if ran || changed == Some(true) {
        v.prune();
        v.post_released();
    }
    changed.map_or(-1, |updated| i32::from(updated || ran))
});

#[cfg(exact_page)]
entry!(exact_account_view_window_visibility(v, focused: bool, hidden: bool) -> i32 {
    match v.call(|engine| engine.set_window_visibility(focused, hidden)) {
        Some(false) => 0,
        Some(true) if v.run() => 1,
        _ => -1,
    }
});

#[cfg(all(exact_app_library, exact_app_streams))]
entry!(exact_account_view_has_pending_latest(v) -> bool {
    let mount = v.mount;
    v.origin().library_streams(mount, false)
});

#[cfg(all(exact_app_library, exact_app_streams))]
entry!(exact_account_view_calls_pump_frame(v) -> bool {
    let mount = v.mount;
    v.origin().library_streams(mount, true)
});

entry!(exact_account_view_run(v) -> bool { v.run() });

entry!(exact_account_view_take_delivery_check(v) -> bool {
    let mount = v.mount;
    v.origin().engine_for(mount).is_ok_and(|engine| engine.take_delivery_check())
});

entry!(exact_account_view_take_haptics(v, context: *mut c_void, emit: exact_apple_session::HapticEmit) -> () {
    let mount = v.mount;
    if let (Some(emit), Ok(engine)) = (emit, v.origin().engine_for(mount)) {
        engine.take_haptics(|kind| emit(context, kind));
    }
});

entry!(exact_account_view_identifiers(v, cursor: *mut Cursor, context: *mut c_void, receive: Receive) -> *mut Cursor {
    let mount = v.mount;
    match v.origin().engine_for(mount).ok().filter(|engine| engine.is_open()) {
        Some(engine) => identifiers::read(engine.engine(), cursor, context, receive),
        None => cursor,
    }
});

entry!(exact_account_view_acknowledge(v, ack: *const Acknowledgement) -> bool {
    let ack = *ack;
    v.verdict("acknowledge the revision presented", |e| e.acknowledge(ack), &[Verdict::Accepted])
});

entry!(exact_account_view_refuse(v, ack: *const Acknowledgement) -> bool {
    let ack = *ack;
    v.verdict("refuse the revision in flight", |e| e.refuse(ack), &[Verdict::Accepted])
});

entry!(exact_account_view_scrolled(v, session: u64, generation: u32, target: *const Target, offset: f64, maximum: f64, completed: bool) -> bool {
    let (record, value) =
        exact_engine_api::scroll_observation(session, generation, *target, offset, maximum, completed);
    v.scrolled(record, value)
});

#[cfg(exact_native)]
exact_apple_session::list_entries!("exact_account_view_", View, |v, record, value| v
    .scrolled(record, value));

#[cfg(exact_native)]
entry!(exact_account_view_native_decision(s, out: *mut exact_scene::NativeDecision) -> bool {
    if out.is_null() {
        return false;
    }
    let Some(decision) = s.call(|engine| Ok(engine.native_decision())) else {
        return false;
    };
    *out = decision;
    true
});

#[cfg(exact_native)]
entry!(exact_account_view_set_presented_dialogs(s, nodes: *const u32, count: usize, snapshot: *const c_void) -> () {
    let open = if count == 0 || nodes.is_null() {
        &[]
    } else {
        slice::from_raw_parts(nodes, count)
    };
    s.call(|engine| {
        engine.report_modal_panels(exact_apple_session::modal_panels(snapshot));
        engine.set_presented_dialogs(open);
        Ok(())
    });
});

entry!(exact_account_view_take_clipboard(v, context: *mut c_void, emit: exact_apple_session::ClipboardEmit) -> () {
    let Some(emit) = emit else { return };
    v.call(|engine| {
        engine.take_clipboard_writes(|text| emit(context, text.as_ptr(), text.len(), 0, 0));
        Ok(())
    });
});

entry!(exact_account_view_url(v, len: *mut usize) -> *const u8 {
    v.output = v.call(|engine| Ok(engine.url().into_bytes())).unwrap_or_default();
    *len = v.output.len();
    v.output.as_ptr()
});

// What the app asked of its windows next: 1 opens one, 2 closes this one, and 0 is nothing. What
// it lends lasts until the next call.
#[cfg(feature = "windows")]
entry!(exact_account_view_take_window_intent(v, url: *mut *const u8, url_len: *mut usize, target: *mut *const u8, target_len: *mut usize, reuse: *mut bool, epoch: *mut u64) -> u32 {
    let intent = v.call(|engine| Ok(engine.pop_window_intent())).flatten();
    let io = &mut v.window;
    exact_apple_session::window::write_window_intent_out(io, intent, url, url_len, target, target_len, reuse, epoch)
});

entry!(exact_account_view_back(v) -> bool {
    v.verdict("go back in the active account", |engine| engine.post(Event::Back), &[Verdict::Queued])
});

#[cfg(any(exact_native, target_os = "ios"))]
entry!(exact_account_view_traverse(v, shown: Acknowledgement, outlet: u32, source: u64, destination: u64) -> bool {
    let event = Event::Traverse { shown, outlet, source, destination };
    v.verdict("return to a visit in the active account", |engine| engine.post(event), &[Verdict::Queued])
});

entry!(exact_account_view_dismiss_modal(v, modal_root_visit: u64, _count: u32) -> bool {
    v.verdict("dismiss the current modal", |engine| {
        engine.post(Event::DismissModal { modal_root_visit })
    }, &[Verdict::Queued])
});

entry!(exact_account_view_set_modal_bounds(v, group: u32, width: f32, height: f32) -> i32 {
    match v.call(|engine| Ok(engine.set_modal_bounds(group, width, height))) {
        Some(Verdict::Accepted) => 1,
        Some(Verdict::Idle | Verdict::Dropped) => 0,
        _ => {
            v.error = "Report valid bounds for a current modal".into();
            -1
        }
    }
});

entry!(exact_account_view_field_edit_queued(v, node: u32, generation: u32) -> bool {
    let target = Target::new(0, node, generation);
    v.call(|engine| Ok(engine.engine().field_edit_queued(target))).unwrap_or(false)
});

entry!(exact_account_view_scroll_quiet(v, node: u32, min: *mut f64, max: *mut f64) -> bool {
    let quiet = v.call(|engine| Ok(engine.engine().scroll_quiet_interval(node)));
    let Some((lo, hi)) = quiet.flatten() else {
        return false;
    };
    (*min, *max) = (lo, hi);
    true
});

#[cfg(any(exact_range_frames, not(exact_core_product)))]
entry!(exact_account_view_read_ranges(v, host: *mut c_void, read: ReadRange, release: unsafe extern "C" fn(*mut c_void)) -> () {
    let reader = range_reader(host, read, release);
    let _ = v.call(|engine| {
        engine.read_ranges(reader);
        Ok(())
    });
});

/// # Safety
/// The applier owns the view, transfers it once and calls nothing on it after.
#[no_mangle]
pub unsafe extern "C" fn exact_account_view_free(raw: *mut c_void) {
    drop(Box::from_raw(raw.cast::<View>()));
}
