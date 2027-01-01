//! The origin's selected entries feed the same revision applier as any other product.
use self::Presentation as View;
#[cfg(test)]
use super::clock::Seed;
use crate::attempt::Certified;
#[cfg(feature = "startup-probe")]
use crate::probe::{EditDoor, Probe, ProbeWake};
#[cfg(feature = "startup-probe")]
use crate::OriginEngine;
use exact_apple_session::identifiers::{self, Cursor, Receive};
use exact_engine_api::{Engine, Event, Verdict, Viewport};
#[cfg(exact_native)]
use exact_engine_api::{ShownIdentity, ShownInputs};
use exact_engine_origin::Collecting as ViewEngine;
use exact_scene::{Acknowledgement, Observation, Target};
#[cfg(any(test, feature = "timer"))]
use std::collections::VecDeque;
#[cfg(feature = "startup-probe")]
use std::sync::Arc;
use std::{ffi::c_void, ptr, slice};

pub(super) struct Presentation {
    #[cfg(not(feature = "startup-probe"))]
    started: Certified,
    #[cfg(feature = "startup-probe")]
    started: exact_origin_start::Started<OriginEngine, EditDoor>,
    #[cfg(exact_native)]
    identity: ShownIdentity,
    #[cfg(feature = "app-modules")]
    modules: Box<Modules>,
    #[cfg(feature = "requests")]
    requests: Box<requests::Requests>,
    error: String,
    output: Vec<u8>,
    #[cfg(any(test, feature = "timer"))]
    clock: HostClock,
    #[cfg(feature = "startup-probe")]
    pub(crate) probe: Arc<Probe>,
}

/// A timed origin's live clock: the host's monotonic reading it lends, and the host reading
/// where the session clock reads zero, which turns a deadline into host time and a wake's
/// host reading back. Only a product whose plan schedules a timer compiles it.
#[cfg(any(test, feature = "timer"))]
#[derive(Default)]
struct HostClock {
    now: Option<extern "C" fn() -> f64>,
    base: f64,
    /// What the host posted since the last deferred run, in arrival order. The input entries
    /// only record; the deferred run moves the clock to each arrival before posting it.
    waiting: VecDeque<Arrival>,
    /// The calibration fault a kept test seeds; the product compiles none.
    #[cfg(test)]
    seed: Option<Seed>,
}

/// One posted arrival, at its session-clock reading.
#[cfg(any(test, feature = "timer"))]
enum Arrival {
    /// An input on its displayed target.
    Input {
        at: f64,
        target: Target,
        input: Event,
    },
    Navigation(f64, Event),
    /// A scroll report that arrived behind waiting input.
    Scroll {
        at: f64,
        record: Observation,
        value: Vec<u8>,
    },
    /// A wake behind waiting input: the cutoff it reached, not an interval from a reading
    /// the input before it will move.
    Wake(f64),
    /// The seed: a wake's interval, measured when it arrived.
    #[cfg(test)]
    Interval(f64),
}

impl Presentation {
    pub(super) fn new(
        started: impl Into<Certified>,
        #[cfg(feature = "startup-probe")] probe: Arc<Probe>,
        #[cfg(feature = "startup-probe")] probe_wake: ProbeWake,
    ) -> *mut c_void {
        let started = started.into();
        #[cfg(feature = "startup-probe")]
        let started = {
            let answers = started.answers();
            started.with_door(|writer| EditDoor::new(writer, answers, probe_wake))
        };
        #[cfg(exact_native)]
        let mut started = started;
        Box::into_raw(Box::new(Self {
            #[cfg(exact_native)]
            identity: started.engine.0.shown_identity(),
            started,
            #[cfg(feature = "app-modules")]
            modules: Box::default(),
            #[cfg(feature = "requests")]
            requests: Box::default(),
            error: String::new(),
            output: Vec::new(),
            #[cfg(any(test, feature = "timer"))]
            clock: HostClock::default(),
            #[cfg(feature = "startup-probe")]
            probe,
        }))
        .cast()
    }

    /// The opener's elapsed sampler and the host reading where it reads zero: the lent host
    /// clock on a timed origin, so its deadlines and wakes share one zero.
    #[cfg(any(test, feature = "timer"))]
    fn sampler(&self) -> Result<(f64, impl FnMut() -> f64 + 'static), String> {
        let now = (self.clock.now).ok_or("lend the host clock before opening a timed origin")?;
        let zero = now();
        Ok((zero, move || (now() - zero).max(0.)))
    }

    #[cfg(not(any(test, feature = "timer")))]
    fn sampler(&self) -> Result<(f64, impl FnMut() -> f64 + 'static), String> {
        Ok((0., super::clock::monotonic()))
    }

    fn open_live<W: FnMut() -> std::time::SystemTime>(
        &mut self,
        url: *const u8,
        len: usize,
        wall: impl FnOnce() -> Option<W>,
    ) -> bool {
        let sampled = self.sampler();
        let kept = self.saved_answers();
        #[cfg(test)]
        let seed = self.clock.seed;
        let opened = self.call(|engine| {
            let (zero, sampler) = sampled?;
            let opened = super::clock::open_live(
                engine,
                (&*location(url, len)?, &*kept),
                sampler,
                wall,
                #[cfg(test)]
                seed,
            )?;
            Ok((zero, opened.1))
        });
        // Keep the host reading where an opened session's clock reads zero.
        #[cfg(any(test, feature = "timer"))]
        if let Some((zero, Some(offset))) = opened {
            self.clock.base = zero - offset;
            #[cfg(test)]
            if self.clock.seed == Some(Seed::IgnoredOffset) {
                self.clock.base = zero;
            }
        }
        opened.is_some()
    }

    /// What the host saved of `keep` resources, for the launch.
    fn saved_answers(&mut self) -> Vec<u8> {
        #[cfg(feature = "requests")]
        return std::mem::take(&mut self.requests.kept);
        #[cfg(not(feature = "requests"))]
        Vec::new()
    }

    /// The session clock's reading of an arrival now, on a timed origin with a lent clock.
    #[cfg(any(test, feature = "timer"))]
    fn arrival(&self) -> Option<f64> {
        self.clock.now.map(|now| now() - self.clock.base)
    }

    /// The deferred run: each waiting arrival in order, the clock first reaching it so a timer
    /// due by then runs before it however late the host's own wake fired. A refused arrival
    /// keeps its error and the later ones still run.
    #[cfg(any(test, feature = "timer"))]
    fn settle(&mut self) -> bool {
        if self.clock.waiting.is_empty() {
            return self.run_engine();
        }
        let mut settled = true;
        let mut first_error = None;
        while let Some(arrival) = self.clock.waiting.pop_front() {
            if !self.arrive(arrival) {
                settled = false;
                first_error.get_or_insert_with(|| std::mem::take(&mut self.error));
                #[cfg(test)]
                if self.clock.seed == Some(Seed::StopAtRefusal) {
                    self.clock.waiting.clear();
                }
            }
        }
        if let Some(error) = first_error {
            self.error = error;
        }
        settled
    }

    /// The clock reaches the arrival, then its input runs. A refused timer turn keeps its
    /// error, and the input behind it still runs.
    #[cfg(any(test, feature = "timer"))]
    fn arrive(&mut self, arrival: Arrival) -> bool {
        let clocked = match &arrival {
            Arrival::Input { at, .. }
            | Arrival::Scroll { at, .. }
            | Arrival::Navigation(at, _)
            | Arrival::Wake(at) => self.clock_to(*at),
            #[cfg(test)]
            Arrival::Interval(by_ms) => self.post_clock(*by_ms),
        };
        let error = std::mem::take(&mut self.error);
        let posted = match arrival {
            Arrival::Input { target, input, .. } => {
                self.post_input(target, input) && self.run_engine()
            }
            Arrival::Scroll { record, value, .. } => self.post_scroll(record, value),
            Arrival::Navigation(_, event) => self.post_navigation(event) && self.run_engine(),
            Arrival::Wake(_) => true,
            #[cfg(test)]
            Arrival::Interval(_) => true,
        };
        if !clocked {
            self.error = error;
        }
        clocked && posted
    }

    /// Whether a text edit for this field waits for the deferred run.
    #[cfg(any(test, feature = "timer"))]
    fn holds_text(&self, node: u32, generation: u32) -> bool {
        self.clock.waiting.iter().any(|arrival| {
            matches!(arrival, Arrival::Input { target, input, .. }
                if input.text_edit_node().is_some() && target.node == node && target.generation == generation)
        })
    }

    /// Settle every timer due by `elapsed` independently of what the live clock reads now,
    /// preserving the first refusal while finishing eligible firings through `elapsed`.
    #[cfg(any(test, feature = "timer"))]
    fn clock_to(&mut self, elapsed: f64) -> bool {
        let engine = &self.started.engine.0;
        let due = engine
            .is_open()
            .then(|| engine.timer_deadline().map(|(due, _)| due))
            .flatten();
        if !due.is_some_and(|due| due <= elapsed) {
            return true;
        }
        let from = engine.now_ms();
        #[cfg(test)]
        if self.clock.seed == Some(Seed::IntervalClock) {
            return self.post_clock((elapsed - from).max(0.));
        }
        let _ = from;
        let ran = self.verdict(
            "advance the clock to the arrival",
            |engine| engine.clock_to(elapsed),
            &[Verdict::Accepted, Verdict::Idle],
        );
        self.prune();
        ran
    }

    #[cfg(test)]
    fn post_clock(&mut self, by_ms: f64) -> bool {
        let sent = self.verdict(
            "post the clock against an open origin session",
            |engine| engine.post(Event::Clock { by_ms: Some(by_ms) }),
            &[Verdict::Queued],
        );
        sent && self.run_engine()
    }

    pub(super) fn pump(&mut self) {
        let _settled = self.started.pump();
        #[cfg(feature = "startup-probe")]
        self.probe.settle(_settled);
        self.prune();
    }

    pub(super) fn post_released(&mut self) {
        self.started.post_released();
    }

    #[cfg(test)]
    pub(super) fn runner_slot(&self, name: &str) -> Option<&exact_plan::Value> {
        self.started.engine.0.slot(name)
    }

    /// A timed origin records input with its arrival for the deferred run.
    fn input(&mut self, target: Target, input: Event) -> bool {
        #[cfg(any(test, feature = "timer"))]
        if let Some(at) = self.arrival() {
            self.clock
                .waiting
                .push_back(Arrival::Input { at, target, input });
            return true;
        }
        self.post_input(target, input)
    }

    fn navigate(&mut self, event: Event) -> bool {
        #[cfg(any(test, feature = "timer"))]
        if let Some(at) = self.arrival() {
            self.clock.waiting.push_back(Arrival::Navigation(at, event));
            return true;
        }
        self.post_navigation(event)
    }

    fn post_navigation(&mut self, event: Event) -> bool {
        self.verdict(
            "navigate in this window",
            |engine| engine.post(event),
            &[Verdict::Queued],
        )
    }

    fn post_input(&mut self, target: Target, input: Event) -> bool {
        #[cfg(exact_native)]
        let identity = self.identity;
        self.verdict(
            "post input against its displayed target",
            |engine| {
                // Capturing the session retires direct posts, even for a targeted Activate.
                #[cfg(exact_native)]
                return engine.post_shown(identity, target.revision, target.generation, input);
                #[cfg(not(exact_native))]
                engine.post(Event::Shown {
                    revision: target.revision,
                    generation: target.generation,
                    input: Box::new(input),
                })
            },
            &[Verdict::Queued],
        )
    }

    #[cfg(feature = "startup-probe")]
    pub(crate) fn probe_engine(&self) -> &ViewEngine {
        &self.started.engine.0
    }

    #[cfg(feature = "startup-probe")]
    pub(crate) fn probe_door(&self) -> &EditDoor {
        self.started.door()
    }

    fn scrolled(&mut self, record: Observation, value: Vec<u8>) -> bool {
        // A timed origin's scroll waits behind waiting input; alone, it runs after the clock
        // reaches its arrival.
        #[cfg(any(test, feature = "timer"))]
        if let Some(at) = self.arrival() {
            let scroll = Arrival::Scroll { at, record, value };
            if self.clock.waiting.is_empty() {
                return self.arrive(scroll);
            }
            self.clock.waiting.push_back(scroll);
            return true;
        }
        self.post_scroll(record, value)
    }

    fn post_scroll(&mut self, record: Observation, value: Vec<u8>) -> bool {
        let verdict = self
            .started
            .engine
            .0
            .post(Event::Observed { record, value });
        if verdict != Verdict::Queued {
            self.post_released();
            self.error = format!("{verdict:?}; check the displayed scroll target");
            return false;
        }
        self.run_engine()
    }

    fn prune(&mut self) {
        let engine = &mut self.started.engine.0;
        #[cfg(all(feature = "app-modules", exact_host_appkit))]
        self.modules.input_tickets.record(engine.engine());
        engine.forget_turns(engine.next_turn_index());
    }

    #[cfg(any(test, exact_restoration_state))]
    fn can_save_window(&self) -> bool {
        true
    }

    fn shown(&mut self) -> Result<&mut ViewEngine, String> {
        Ok(&mut self.started.engine.0)
    }

    fn call<T>(&mut self, f: impl FnOnce(&mut ViewEngine) -> Result<T, String>) -> Option<T> {
        let result = self.shown().and_then(f);
        self.post_released();
        self.remember(result)
    }
}

macro_rules! entry {
    ($origin:ident | $account:ident $args:tt -> $out:ty $body:block) => {
        entry!($origin $args -> $out $body);
    };
    ($name:ident($owner:ident $(, $argument:ident : $type:ty)*) -> $out:ty $body:block) => {
        // The applier calls on main with a live, exclusive session and readable inputs.
        #[no_mangle]
        pub(super) unsafe extern "C" fn $name(raw: *mut c_void, $($argument: $type),*) -> $out {
            let $owner = &mut *raw.cast::<Presentation>();
            $body
        }
    };
}

#[cfg(feature = "app-modules")]
type ModuleCalls = exact_apple_session::app_modules::Pending<
    <exact_apple_session::CoreEngine as Engine>::Capability,
>;

#[cfg(feature = "app-modules")]
#[derive(Default)]
struct Modules {
    pending: ModuleCalls,
    #[cfg(exact_host_appkit)]
    input_tickets: exact_apple_session::app_modules::InputTickets,
}

#[cfg(feature = "app-modules")]
mod modules {
    use super::*;
    use exact_apple_session::app_modules::{provider_reply, Cancel, Receive};

    impl Presentation {
        // A sample can write rows, and a timer can commit even when it cancels
        // the sample. Settle those turns before taking more calls.
        pub(super) fn module_turn<T>(
            &mut self,
            run: impl FnOnce(&mut ModuleCalls, &mut exact_apple_session::CoreEngine) -> T,
        ) -> (T, bool) {
            let engine = &mut self.started.engine.0;
            let before = engine.next_turn_index();
            let result = run(&mut self.modules.pending, engine.engine_mut());
            engine.settle(before);
            let changed = before != engine.next_turn_index();
            self.post_released();
            self.prune();
            (result, changed)
        }
    }

    entry!(exact_origin_modules_take(s, owner: *mut c_void, activated: bool, receive: Receive, cancel: Cancel) -> () {
        let opening = s.started.engine.0.collection_opening();
        #[cfg(exact_host_appkit)]
        let tickets = s.modules.input_tickets.take(activated, opening);
        if opening {
            return;
        }
        let (notices, _) = s.module_turn(|calls, engine| {
            #[cfg(exact_host_appkit)]
            return calls.collect_input(engine, &tickets);
            #[cfg(not(exact_host_appkit))]
            calls.collect(engine, activated)
        });
        for notice in notices {
            notice.send(owner, receive, cancel);
        }
    });

    entry!(exact_origin_modules_live(s, ticket: u64) -> bool {
        s.modules.pending.accepts(s.started.engine.0.engine(), ticket)
    });

    entry!(exact_origin_modules_issuer(s, ticket: u64, len: &mut usize) -> *const u8 {
        let name = s.modules.pending.issuer(s.started.engine.0.engine(), ticket);
        *len = name.map_or(0, str::len);
        name.map_or(ptr::null(), str::as_ptr)
    });

    #[cfg(not(exact_host_appkit))]
    entry!(exact_origin_modules_retire(s, ticket: u64) -> bool {
        s.module_turn(|calls, engine| calls.retire(engine, ticket)).0
    });

    entry!(exact_origin_modules_publish(s, ticket: u64, bytes: *const u8, len: usize, take: &mut bool) -> bool {
        let (accepted, changed) = s.module_turn(|calls, engine| {
            !bytes.is_null() && calls.publish(engine, ticket, slice::from_raw_parts(bytes, len)) == Verdict::Accepted
        });
        *take = accepted || changed;
        accepted
    });

    entry!(exact_origin_modules_reply(s, ticket: u64, success: bool, bytes: *const u8, len: usize) -> bool {
        let body = if bytes.is_null() { &[] } else { slice::from_raw_parts(bytes, len) };
        s.module_turn(|calls, engine| calls.complete(engine, ticket, provider_reply(success, body))).1
    });
}

#[cfg(feature = "requests")]
#[path = "requests.rs"]
mod requests;

// The collection envelope has already been decoded when the view mounts.
#[cfg(any(exact_app_library, feature = "script"))]
#[no_mangle]
pub unsafe extern "C" fn exact_origin_calls_start(
    raw: *mut c_void,
    plan: *const u8,
    len: usize,
    input: *const u8,
    input_len: usize,
    library: *const std::ffi::c_char,
    context: *mut c_void,
    notify: unsafe extern "C" fn(*mut c_void, bool),
    release: unsafe extern "C" fn(*mut c_void),
) -> *mut c_void {
    let shared = raw
        .cast::<Presentation>()
        .as_ref()
        .map(|s| s.started.engine.0.engine().shared_plan());
    exact_apple_session::mac_calls::start_with_plan(
        shared, plan, len, input, input_len, library, context, notify, release,
    )
}

#[cfg(any(exact_app_library, feature = "script"))]
#[no_mangle]
pub unsafe extern "C" fn exact_origin_app_calls_pump(
    worker: *mut c_void,
    raw: *mut c_void,
) -> bool {
    pump_calls(worker, raw, false)
}

#[cfg(all(exact_app_library, exact_app_streams))]
#[no_mangle]
pub unsafe extern "C" fn exact_origin_app_calls_pump_frame(
    worker: *mut c_void,
    raw: *mut c_void,
) -> bool {
    pump_calls(worker, raw, true)
}

#[cfg(any(exact_app_library, feature = "script"))]
unsafe fn pump_calls(worker: *mut c_void, raw: *mut c_void, flush_latest: bool) -> bool {
    fn settle(s: &mut Presentation, before: u64) {
        s.started.engine.0.settle(before);
        s.post_released();
        s.prune();
    }

    let Some(s) = raw.cast::<Presentation>().as_mut() else {
        return false;
    };
    #[cfg(feature = "app-modules")]
    exact_apple_session::mac_calls::take_worker_modules(worker, |take| {
        let mut inbox = exact_apple_session::app_modules::Inbox::default();
        take(&mut inbox);
        s.modules.pending.append(&mut inbox);
    });
    let result = exact_apple_session::mac_calls::exchange_origin_calls(
        worker,
        s,
        flush_latest,
        |s| s.started.engine.0.engine_mut(),
        settle,
        |s| Ok(s.take_worker_calls()),
    );
    result.is_ok()
}

#[cfg(any(exact_app_library, feature = "script"))]
impl Presentation {
    fn take_worker_calls(
        &mut self,
    ) -> Vec<exact_engine_api::Call<<exact_apple_session::CoreEngine as Engine>::Capability>> {
        // The first sample can write a row as soon as the worker receives the call.
        if self.started.engine.0.collection_opening() {
            return Vec::new();
        }
        #[cfg(all(feature = "app-modules", feature = "data-actor"))]
        return self
            .module_turn(|calls, engine| calls.worker_calls(engine))
            .0;
        #[cfg(all(feature = "app-modules", not(feature = "data-actor")))]
        return self.modules.pending.take_ordinary();
        #[cfg(not(feature = "app-modules"))]
        exact_engine_api::Calls::take_calls(self.started.engine.0.engine_mut())
    }
}

include!("../../src/origin_view.rs");

#[cfg(exact_host_appkit)]
entry!(exact_origin_view_take_clipboard(v, context: *mut c_void, emit: exact_apple_session::ClipboardEmit) -> () {
    v.call(|view| {
        view.engine_mut().take_clipboard_items(|text, node, generation| {
            exact_apple_session::emit_clipboard(emit, context, text, node, generation)
        });
        Ok(())
    });
});

#[cfg(exact_widget_values)]
entry!(exact_origin_view_widget_values(s, names: *const u8, len: usize, text: *mut *const u8, size: *mut usize) -> i32 {
    let (Ok(names), Ok(view)) = (read(names, len), s.engine()) else {
        return 0;
    };
    match exact_apple_session::widget_values::snapshot(view.engine, names) {
        Ok(value) => s.output = value.into_bytes(),
        Err(status) => return status,
    }
    (*text, *size) = (s.output.as_ptr(), s.output.len());
    1
});

measured_entries!("exact_origin_view_");

#[cfg(all(feature = "windows", not(feature = "startup-probe")))]
mod windows {
    use super::*;

    entry!(exact_origin_view_join(s, id: u64, width: f32, height: f32, font: f32, measure: exact_apple_session::StyledMeasure) -> *mut c_void {
        let viewport = exact_apple_session::host_viewport(width, height, font);
        let joined = s.started.join(id, viewport, measure);
        s.remember(joined).map_or(ptr::null_mut(), Presentation::new)
    });

    entry!(exact_origin_view_epoch(s) -> u64 { s.started.epoch() });

    #[cfg(exact_host_appkit)]
    entry!(exact_origin_view_protocol_window(s, bytes: *const u8, len: usize, candidates: *const exact_apple_session::window::ExactWindowCandidate, count: usize, recipient: *mut u64) -> bool {
        exact_apple_session::window::protocol_window(s.started.app(), bytes, len, candidates, count, recipient)
    });

    #[cfg(exact_host_appkit)]
    entry!(exact_origin_view_unnamed(s) -> () {
        s.started.engine.0.engine_mut().set_window_name(String::new());
    });

    entry!(exact_origin_view_matches_target(s, bytes: *const u8, len: usize) -> bool {
        read(bytes, len).is_ok_and(|target| {
            s.started.engine.0.engine().window_target_id(Some(true)).as_deref() == Some(target)
        })
    });

    entry!(exact_origin_view_take_window_intent(s, url: *mut *const u8, url_len: *mut usize, target: *mut *const u8, target_len: *mut usize, reuse: *mut bool, epoch: *mut u64) -> u32 {
        let intent = s.started.engine.0.pop_window_intent();
        exact_apple_session::window::write_window_intent_out(&mut s.started.io, intent, url, url_len, target, target_len, reuse, epoch)
    });
}

entry!(exact_origin_view_url(s, len: *mut usize) -> *const u8 {
    s.output = s.started.engine.0.engine().url().into_bytes();
    *len = s.output.len();
    s.output.as_ptr()
});

#[cfg(target_os = "ios")]
entry!(exact_origin_view_attach_inspector(s, visit: u64, owner: exact_apple_session::ContentOwnerId, attached: bool) -> i32 {
    s.report_layout(|engine| engine.attach_inspector(visit, owner, attached))
});

#[cfg(target_os = "ios")]
entry!(exact_origin_view_traverse(s, shown: Acknowledgement, outlet: u32, source: u64, destination: u64) -> bool {
    s.navigate(Event::Traverse { shown, outlet, source, destination })
});

#[cfg(target_os = "ios")]
entry!(exact_origin_view_dismiss_modal(s, modal_root_visit: u64, _count: u32) -> bool {
    s.navigate(Event::DismissModal { modal_root_visit })
});

#[cfg(target_os = "ios")]
entry!(exact_origin_view_set_modal_bounds(s, group: u32, width: f32, height: f32) -> i32 {
    match s.call(|engine| Ok(engine.set_modal_bounds(group, width, height))) {
        Some(Verdict::Accepted) => 1,
        Some(Verdict::Idle | Verdict::Dropped) => 0,
        _ => {
            s.error = "Report valid bounds for a current modal".into();
            -1
        }
    }
});

entry!(exact_origin_view_open(s, url: *const u8, len: usize) -> bool {
    let kept = s.saved_answers();
    s.call(|engine| super::clock::open_location(engine, (&*location(url, len)?, &*kept))).is_some()
});

// A refused publication can leave the engine opening with no more answers due.
#[cfg(target_os = "macos")]
entry!(exact_origin_view_waiting_for_records(s) -> bool {
    #[cfg(all(feature = "windows", not(feature = "startup-probe")))]
    let waiting = s.started.waiting_for_read();
    #[cfg(any(not(feature = "windows"), feature = "startup-probe"))]
    let waiting = s.started.outstanding != 0;
    waiting && s.started.engine.0.collection_opening()
});

#[cfg(target_os = "macos")]
entry!(exact_origin_view_refresh_wall_clock(s) -> bool {
    s.call(|engine| {
        let (zone, locales) = exact_apple_session::collection_place();
        super::clock::refresh_wall(engine, std::time::SystemTime::now, zone, locales)
    }).is_some()
});

entry!(exact_origin_view_open_wall(s, url: *const u8, len: usize) -> bool {
    let kept = s.saved_answers();
    s.call(|engine| {
        super::clock::open_wall(engine, (&*location(url, len)?, &*kept), || (std::time::SystemTime::now(), 0.))
    })
    .is_some()
});

entry!(exact_origin_view_open_clocked(s, url: *const u8, len: usize) -> bool {
    s.open_live(url, len, super::clock::with_wall(std::time::SystemTime::now))
});

entry!(exact_origin_view_open_monotonic(s, url: *const u8, len: usize) -> bool {
    s.open_live(url, len, super::clock::no_wall)
});

#[cfg(any(test, feature = "timer"))]
entry!(exact_origin_view_live_clock(s, now: extern "C" fn() -> f64) -> bool {
    s.clock.now = Some(now);
    if !s.started.engine.0.is_open() {
        return true;
    }
    let start = s.started.engine.0.now_ms();
    // An open session keeps its reading: the host's reading now is where it reads `start`.
    let base = now() - start;
    s.clock.base = base;
    s.verdict(
        "lend the clock to an open origin session",
        |engine| engine.live_clock(Box::new(move || now() - base)),
        &[Verdict::Accepted],
    )
});

#[cfg(any(test, feature = "timer"))]
entry!(exact_origin_view_clock_origin(view) -> f64 { view.clock.base });

#[cfg(any(test, feature = "timer"))]
entry!(exact_origin_view_deadline(s, now: f64, at: *mut f64, leeway: *mut f64) -> bool {
    let Some((due, tolerance)) = s
        .started
        .engine
        .0
        .is_open()
        .then(|| s.started.engine.0.timer_deadline())
        .flatten()
    else {
        return false;
    };
    let when = s.clock.base + due;
    let wait = (when - now).max(0.);
    (*at, *leeway) = (when, tolerance.max(wait / 10.));
    true
});

// A wake behind waiting input waits with it, at the cutoff it reached.
#[cfg(any(test, feature = "timer"))]
entry!(exact_origin_view_wake(s, now: f64) -> bool {
    let cutoff = now - s.clock.base;
    if s.clock.waiting.is_empty() {
        return s.clock_to(cutoff);
    }
    s.clock.waiting.push_back(Arrival::Wake(cutoff));
    true
});

#[cfg(any(test, feature = "timer"))]
entry!(exact_origin_view_run(s) -> bool { s.settle() });

#[cfg(not(any(test, feature = "timer")))]
entry!(exact_origin_view_run(s) -> bool { s.run_engine() });

entry!(exact_origin_view_back(s) -> bool { s.navigate(Event::Back) });

entry!(exact_origin_view_take_delivery_check(s) -> bool {
    s.started.engine.0.take_delivery_check()
});

entry!(exact_origin_view_take_haptics(s, context: *mut c_void, emit: exact_apple_session::HapticEmit) -> () {
    if let Some(emit) = emit {
        s.started.engine.0.take_haptics(|kind| emit(context, kind));
    }
});

entry!(exact_origin_view_identifiers(s, cursor: *mut Cursor, context: *mut c_void, receive: Receive) -> *mut Cursor {
    let engine = &s.started.engine.0;
    if engine.is_open() {
        identifiers::read(engine.engine(), cursor, context, receive)
    } else {
        cursor
    }
});

entry!(exact_origin_view_acknowledge(s, ack: *const Acknowledgement) -> bool {
    s.verdict("acknowledge the revision presented", |engine| engine.acknowledge(*ack), &[Verdict::Accepted])
});

entry!(exact_origin_view_refuse(s, ack: *const Acknowledgement) -> bool {
    s.verdict("refuse the revision in flight", |engine| engine.refuse(*ack), &[Verdict::Accepted])
});

#[cfg(any(exact_range_frames, not(exact_core_product)))]
entry!(exact_origin_view_read_ranges(s, host: *mut c_void, read: exact_apple_session::ReadRange, release: unsafe extern "C" fn(*mut c_void)) -> () {
    let reader = exact_apple_session::range_reader(host, read, release);
    s.started.engine.0.read_ranges(reader);
});

entry!(exact_origin_view_scroll_quiet(s, node: u32, min: *mut f64, max: *mut f64) -> bool {
    let engine = &s.started.engine.0;
    if !engine.is_open() {
        return false;
    }
    let Some((lo, hi)) = engine.engine().scroll_quiet_interval(node) else {
        return false;
    };
    (*min, *max) = (lo, hi);
    true
});

entry!(exact_origin_view_scrolled(s, session: u64, generation: u32, target: *const Target, offset: f64, maximum: f64, completed: bool) -> bool {
    let (record, value) =
        exact_engine_api::scroll_observation(session, generation, *target, offset, maximum, completed);
    s.scrolled(record, value)
});

#[cfg(exact_native)]
exact_apple_session::list_entries!("exact_origin_view_", Presentation, |s, record, value| s
    .scrolled(record, value));

entry!(exact_origin_view_field_edit_queued(s, node: u32, generation: u32) -> bool {
    #[cfg(any(test, feature = "timer"))]
    if s.holds_text(node, generation) {
        return true;
    }
    s.started.engine.0.engine().field_edit_queued(Target::new(0, node, generation))
});

#[cfg(exact_native)]
entry!(exact_origin_view_native_decision(s, out: *mut exact_scene::NativeDecision) -> bool {
    if out.is_null() {
        return false;
    }
    *out = s.started.engine.0.native_decision();
    true
});

#[cfg(exact_native)]
entry!(exact_origin_view_set_presented_dialogs(s, nodes: *const u32, count: usize, snapshot: *const c_void) -> () {
    let open = if count == 0 || nodes.is_null() {
        &[]
    } else {
        slice::from_raw_parts(nodes, count)
    };
    s.started.engine.0.report_modal_panels(exact_apple_session::modal_panels(snapshot));
    s.started.engine.0.set_presented_dialogs(open);
});

#[cfg(exact_canvas_images)]
entry!(exact_origin_view_image_sizes(
    s,
    records: *const exact_scene::NaturalImageSize,
    n: usize,
    arena: *const u8,
    len: usize
) -> bool {
    if n == 0 {
        return true;
    }
    let result = exact_apple_session::decode_image_sizes(records, n, arena, len);
    let Some(decoded) = s.remember(result) else {
        return false;
    };
    s.verdict(
        "report natural image sizes against an open origin session",
        |engine| engine.image_sizes(&decoded),
        &[Verdict::Accepted, Verdict::Idle, Verdict::Dropped],
    )
});

/// # Safety
/// The applier owns the session, transfers it once and performs no further calls.
#[no_mangle]
pub(super) unsafe extern "C" fn exact_origin_view_free(raw: *mut c_void) {
    drop(Box::from_raw(raw.cast::<Presentation>()));
}

#[cfg(test)]
#[path = "../tests/support/identifiers.rs"]
mod identifier_tests;

#[cfg(all(test, not(feature = "startup-probe")))]
#[path = "../tests/support/timer.rs"]
mod timer_tests;

#[cfg(all(
    test,
    feature = "script",
    feature = "app-modules",
    not(feature = "startup-probe")
))]
#[path = "../tests/support/script.rs"]
mod script_tests;
