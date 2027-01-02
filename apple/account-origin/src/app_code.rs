//! Compiled app code (`app.rs`, `app.c`, `app.swift`) inside the Apple account-origin host
//! (LLP 1279). Calls exported by compiled libraries run on their library thread; remaining calls
//! stay with `app.ts` / `dataActor`. Each change of login resets open libraries immediately.
use exact_auth_door::DoorCapability;
use exact_engine_api::{Call, Reply};
pub use exact_library_session::AppLibraries;
#[cfg(not(exact_app_http))]
use exact_library_session::NoNetwork;
use exact_library_session::{abi, Libraries as SessionLibraries};
use std::sync::Arc;

type Scope = (u64, u64);

struct Pending {
    id: u64,
    capability: DoorCapability,
}

pub(crate) struct Libraries {
    inner: SessionLibraries<Pending>,
    scope: Option<Scope>,
    #[cfg(exact_app_http)]
    http: Arc<std::sync::OnceLock<exact_apple_session::library_http::Hooks>>,
}

impl Libraries {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let weak = Arc::downgrade(&wake);
        Self {
            inner: SessionLibraries::new(move || {
                if let Some(wake) = weak.upgrade() {
                    wake();
                }
            }),
            scope: None,
            #[cfg(exact_app_http)]
            http: Arc::default(),
        }
    }

    pub fn set_plan(&mut self, plan: &exact_plan::Plan) {
        self.inner.set_plan(plan);
    }

    /// # Safety
    /// `app` is what the build linked or loaded for this app.
    pub unsafe fn install(&mut self, app: &AppLibraries) -> Result<(), String> {
        #[cfg(exact_app_http)]
        {
            let http = self.http.clone();
            self.inner.install(app, &abi::Platform::NONE, |grants| {
                let http = http.clone();
                exact_library_session::network::Network::new(
                    grants,
                    Arc::new(move || {
                        let hooks = http.get().ok_or("the host installed no HTTP pool")?;
                        hooks.open_client()
                    }),
                )
            })
        }
        #[cfg(not(exact_app_http))]
        {
            self.inner
                .install(app, &abi::Platform::NONE, |_| Ok((NoNetwork, ())))
        }
    }

    #[cfg(exact_app_http)]
    pub fn send_with(&self, hooks: exact_apple_session::library_http::Hooks) {
        let _ = self.http.set(hooks);
    }

    pub fn follow(&mut self, scope: Scope) {
        if self.scope.is_some_and(|prior| prior != scope) {
            self.inner.reset("the account changed");
        }
        self.scope = Some(scope);
    }

    pub fn take(&mut self, calls: &mut Vec<Call<DoorCapability>>, requests: &mut u64) {
        // Window engines number their tickets alike. The libraries share one reply queue.
        let mut compiled = calls
            .extract_if(.., |call| self.inner.owner(&call.source).is_some())
            .map(|call| {
                *requests += 1;
                Call {
                    capability: Pending {
                        id: *requests,
                        capability: call.capability,
                    },
                    target: call.target,
                    source: call.source,
                    args: call.args,
                }
            })
            .collect();
        self.inner
            .take_window_calls(&mut compiled, |pending| pending.id, cfg!(exact_app_streams));
    }

    pub fn retain(&mut self, mut live: impl FnMut(&DoorCapability) -> bool) {
        self.inner.retain(|pending| live(&pending.capability));
    }

    #[cfg(test)]
    pub fn active(&self) -> usize {
        self.inner.iter_active_call_ids().count()
    }

    pub fn answers(&mut self) -> Vec<(DoorCapability, Reply)> {
        self.inner
            .answers()
            .into_iter()
            .map(|(pending, reply)| (pending.capability, reply))
            .collect()
    }

    #[cfg(exact_app_streams)]
    pub fn retired(&self, generation: u64) -> bool {
        self.scope.is_some_and(|(prior, _)| prior != generation)
    }

    #[cfg(exact_app_streams)]
    pub fn buffered(&self) -> bool {
        self.inner.has_unparked(|_| true)
    }

    #[cfg(exact_app_streams)]
    pub fn pending(&self, window: u64) -> bool {
        self.inner
            .has_pending_latest_for(|p| p.capability.window() == window)
    }

    #[cfg(all(test, exact_app_streams))]
    pub fn busy(&self) -> bool {
        self.inner.is_busy()
    }

    #[cfg(all(test, exact_app_streams))]
    pub fn active_stream(&self) -> DoorCapability {
        let (lib, id) = self.inner.iter_active_call_ids().next().unwrap();
        self.inner.cap_for_call(lib, id).unwrap().capability.clone()
    }

    #[cfg(exact_app_streams)]
    /// Drain samples left in the inbox when a login retires, even if
    /// its window will never get another display callback.
    pub fn drain<
        B: exact_secrets::LeasedBackend + 'static,
        D: exact_store_api::StoreDirectory + 'static,
        W: crate::Shows,
    >(
        &mut self,
        door: &mut exact_auth_door::AccountDoor<B, D, W>,
        frame: Option<u64>,
    ) {
        use exact_auth_door::CompiledRead;
        use exact_library_session::{StreamNotice, StreamSampleData};
        let generation = door.generation();
        self.inner.drain_window_streams(
            |p| frame == Some(p.capability.window()) || p.capability.generation() != generation,
            |notice| {
                let (cap, step) = match notice {
                    StreamNotice::Opened { cap, lossless } => {
                        (&cap.capability, CompiledRead::Open { lossless })
                    }
                    StreamNotice::Sample {
                        cap,
                        sequence,
                        sample,
                    } => {
                        let value = match sample {
                            StreamSampleData::Bytes(b) => CompiledRead::Value(sequence, b),
                            StreamSampleData::RawBytes(b) => CompiledRead::Bytes(sequence, b),
                            StreamSampleData::Table(t) => CompiledRead::Table(sequence, t),
                        };
                        (&cap.capability, value)
                    }
                    StreamNotice::Ended { ref cap } => (&cap.capability, CompiledRead::End),
                    StreamNotice::Failed { ref cap, failure } => {
                        (&cap.capability, CompiledRead::Failed(failure))
                    }
                };
                door.compiled_read(cap, step);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_origin_app_code_resets_when_scope_changes() {
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = woken.clone();
        let mut libs = Libraries::new(Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        libs.follow((1, 0));
        assert_eq!(libs.scope, Some((1, 0)));
        libs.follow((1, 0));
        assert_eq!(libs.scope, Some((1, 0)));
        libs.follow((2, 0));
        assert_eq!(libs.scope, Some((2, 0)));
        assert!(libs.answers().is_empty());
    }
}
