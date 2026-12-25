//! Linked Rust providers hand work to a worker and post replies to the session owner.
use crate::{BootInputs, Session};
use exact_core_engine::{Capability, DataPath};
use exact_engine_api::{Call, CallFailure, Engine, Reply, Ticket, Verdict};
use std::collections::{btree_map::Entry, BTreeMap};
use std::sync::Arc;

#[cfg(any(feature = "ibex-carrier", exact_local_calls))]
compile_error!("only one carrier may drain app sources");

pub type SourceResult = Result<Vec<u8>, CallFailure>;
pub type SourceWake = Arc<dyn Fn() + Send + Sync>;
pub type SourceProvider = Box<dyn FnMut(&mut dyn SourceSession, u64)>;
pub type SourceFactory = fn(SourceWake) -> SourceProvider;
pub type SourceRegistration = (&'static [&'static str], SourceFactory);

pub trait SourceSession {
    /// Release calls in issue order after servicing transport at the host's current time.
    fn take_source_calls(&mut self, now_ms: u64) -> Vec<Call<Capability>>;
    /// Drain revoked tickets once, excluding cancellations already returned by complete_source.
    fn take_source_cancels(&mut self) -> Vec<Ticket>;
    /// A registered provider can answer a call only on a later turn.
    fn complete_source(&mut self, cap: &Capability, result: SourceResult, now_ms: u64) -> Verdict;
}

/// Invoke once in the app's cdylib with the plan's ordered app source names.
/// Build the app and host together with `--cfg exact_rust_sources`. Compile
/// `sources/RustSources.kt` in place of `RustSourcesStub.kt` in the Android host.
/// If the app limits JNI exports, include `Java_exact_android_RustSources_*`.
/// The factory returns a dispatcher that runs on the session owner. Drain
/// cancellations and replies before sending new calls to a worker. Queue
/// each result before calling `wake()` and stop the worker on drop.
#[macro_export]
macro_rules! register_rust_sources {
    ($names:expr, $factory:expr) => {
        fn exact_android_source_factory() -> $crate::SourceRegistration {
            (&$names, |wake| Box::new(($factory)(wake)))
        }
        $crate::__exact_android_launchers!(exact_android_source_factory);
    };
}

#[cfg(any(target_os = "android", exact_android_open_url))]
#[doc(hidden)]
#[macro_export]
macro_rules! __exact_android_launchers {
    ($factory:ident) => {
        $crate::Java_exact_android_RustSources_createStandalone!($factory);
        $crate::Java_exact_android_Native_createInApp!($factory);
        $crate::Java_exact_android_WallClockNative_create!($factory);
    };
}

#[cfg(not(any(target_os = "android", exact_android_open_url)))]
#[doc(hidden)]
#[macro_export]
macro_rules! __exact_android_launchers {
    ($factory:ident) => {};
}

#[cfg(not(exact_wall_clock))]
#[doc(hidden)]
#[macro_export]
macro_rules! Java_exact_android_WallClockNative_create {
    ($factory:ident) => {};
}

impl BootInputs<'_> {
    pub fn with_linked_sources(
        mut self,
        (names, factory): SourceRegistration,
        wake: SourceWake,
    ) -> Self {
        self.rust_sources = names;
        self.source_provider = Some((wake, factory));
        self
    }
}

pub(crate) fn start_provider(
    (wake, factory): (SourceWake, SourceFactory),
) -> (SourceWake, SourceProvider) {
    // Workers must not keep the Activity alive after the session closes.
    let weak = Arc::downgrade(&wake);
    let pump = factory(Arc::new(move || {
        if let Some(owner) = weak.upgrade() {
            owner();
        }
    }));
    (wake, pump)
}

// HTTP drains the engine's mixed cancellation queue. Keep only the calls handed to this provider.
#[derive(Default)]
pub(crate) struct SourceCalls {
    issued: BTreeMap<Ticket, Capability>,
    dispatching: Option<Vec<Capability>>,
}

impl Session {
    /// Check the auth fence before accepting any worker reply.
    pub fn owner_wake(&mut self, now_ms: u64) -> bool {
        self.sync_auth_fence_at(now_ms) || self.dispatch_sources(now_ms)
    }

    pub(crate) fn dispatch_sources(&mut self, now_ms: u64) -> bool {
        // The dispatcher can pump HTTP work without reentering itself.
        let Some(mut provider) = self.provider.take() else {
            return false;
        };
        let progress = |s: &Session| {
            (
                s.engine.next_turn_index(),
                s.transport.started.len(),
                s.transport.aborted.len(),
            )
        };
        let before = progress(self);
        // Make the batch eligible for delivery only after the dispatcher has returned.
        self.source_calls.dispatching = Some(Vec::new());
        (provider.1)(self, now_ms);
        let batch = self.source_calls.dispatching.take().unwrap();
        let changed = progress(self) != before;
        self.source_calls
            .issued
            .extend(batch.into_iter().map(|cap| (cap.ticket(), cap)));
        self.provider = Some(provider);
        changed
    }
}

impl SourceSession for Session {
    fn take_source_calls(&mut self, now_ms: u64) -> Vec<Call<Capability>> {
        self.drain_engine();
        self.pump_loader(now_ms);
        let mut calls = self.engine.released_calls();
        calls.retain(|call| self.engine.check_reply_admitted(&call.capability).is_ok());
        let caps = calls.iter().map(|c| c.capability.clone());
        if let Some(batch) = &mut self.source_calls.dispatching {
            batch.extend(caps);
        } else {
            self.source_calls
                .issued
                .extend(caps.map(|cap| (cap.ticket(), cap)));
        }
        calls
    }

    fn take_source_cancels(&mut self) -> Vec<Ticket> {
        self.drain_engine();
        self.source_calls
            .issued
            .extract_if(.., |_, cap| self.engine.check_reply_admitted(cap).is_err())
            .map(|(ticket, _)| ticket)
            .collect()
    }

    fn complete_source(&mut self, cap: &Capability, result: SourceResult, now_ms: u64) -> Verdict {
        self.drain_engine();
        let admission = self.engine.check_reply_admitted(cap);
        let Entry::Occupied(entry) = self.source_calls.issued.entry(cap.ticket()) else {
            return admission.err().unwrap_or(Verdict::ReplyRefused);
        };
        let verdict = match admission {
            Ok(()) => self.engine.deliver(cap, Reply::Called(result)),
            Err(reason) => reason,
        };
        // Another session can have the same ticket. Retire only our own revoked call.
        if self.engine.check_reply_admitted(entry.get()).is_err() {
            entry.remove();
        }
        if admission.is_ok() {
            self.drain_engine();
            self.pump_loader(now_ms);
        }
        verdict
    }
}
