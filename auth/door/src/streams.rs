//! The credentials of a stream that the shown engine reads (LLP 1016.000 D11, LLP 1172.009 E5).
//! The host owns the connection, which outlives any one answer, so it has no capability.
use crate::work::Unfilled;
use crate::{AccountDoor, AccountEngine, DoorCapability, Unheld};
use exact_engine_api::{Engine, Reply, Verdict};
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;

/// Why a stream was not opened. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unopened {
    /// Another holder has the store's lease. Ask again at [`AccountDoor::deadline`].
    Busy,
    /// The engine that asked is retired.
    Retired,
    /// What the engine hears, with no credential in it.
    Refused(String),
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountDoor<'_, B, D> {
    /// Open a stream at `url` through `open`, its credentials filled now, for the engine shown at
    /// `generation`. The login is checked as in [`AccountDoor::dispatch`], and `open` likewise only
    /// hands the request off. An expired credential is refused: a stream asks for no refresh.
    pub fn open_stream<R>(
        &mut self,
        generation: u64,
        url: &str,
        headers: Vec<(String, String)>,
        open: impl FnOnce(Vec<(String, String)>) -> R,
    ) -> Result<R, Unopened> {
        self.open_window_stream(generation, |door| door.engine(), url, headers, open)
    }
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: crate::Windows>
    AccountDoor<'_, B, D, W>
{
    /// Stop the window's connection as soon as its login retires. Closing the
    /// window or ending the stream drops the strong reference.
    #[cfg(feature = "stream-retirement")]
    pub fn retire_stream(&mut self, stop: std::rc::Weak<dyn Fn()>) {
        self.streams.retain(|s| s.strong_count() != 0);
        self.streams.push(stop);
    }

    /// Select the mounted window again after checking the committed login.
    pub fn open_window_stream<R>(
        &mut self,
        generation: u64,
        window: impl FnOnce(&mut Self) -> Option<&mut crate::AccountEngine>,
        url: &str,
        headers: Vec<(String, String)>,
        open: impl FnOnce(Vec<(String, String)>) -> R,
    ) -> Result<R, Unopened> {
        self.follow();
        if self.contended {
            return Err(Unopened::Busy);
        }
        if self.generation() != generation || self.verified != self.opened || self.leaving() {
            return Err(Unopened::Retired);
        }
        let engine = window(self).ok_or(Unopened::Retired)?;
        let seal = engine.account_seal().unwrap_or_default().to_owned();
        let headers = match self.fill(headers, &seal, url) {
            Ok(headers) => headers,
            Err(Unfilled::Busy) => {
                self.contended = true;
                return Err(Unopened::Busy);
            }
            Err(Unfilled::Expired(why) | Unfilled::Refused(why)) => {
                return Err(Unopened::Refused(why))
            }
        };
        let (mut open, mut opened) = (Some((open, headers)), None);
        let held = self.committed.holding(self.opened, false, &mut || {
            opened = open.take().map(|(open, headers)| open(headers));
        });
        match (held, opened) {
            (Ok(()), Some(opened)) => Ok(opened),
            (Err(Unheld::Busy), _) => {
                self.contended = true;
                Err(Unopened::Busy)
            }
            _ => Err(Unopened::Retired),
        }
    }
}

/// One step of an iterator, on its original engine ticket.
#[cfg(feature = "account-actor")]
pub enum ActorRead {
    Open,
    Value(u64, Vec<u8>),
    End,
}

/// A compiled stream keeps the ticket of its resource until it ends.
#[cfg(feature = "compiled-streams")]
pub enum CompiledRead {
    Open { lossless: bool },
    Value(u64, Vec<u8>),
    Table(u64, exact_engine_api::SharedBytes),
    Bytes(u64, exact_engine_api::SharedBytes),
    Failed(exact_engine_api::CallFailure),
    End,
}

#[cfg(feature = "compiled-streams")]
impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: crate::Windows>
    AccountDoor<'_, B, D, W>
{
    /// Includes steps that waited for another holder of the credential lease.
    pub fn stale_compiled_reads(&self) -> u64 {
        self.stale_compiled
    }

    pub fn compiled_read(&mut self, cap: &DoorCapability, step: CompiledRead) -> Verdict {
        self.deliver_step(cap, Delivery::Compiled(step))
    }
}

pub(crate) enum Delivery {
    #[cfg(feature = "compiled-streams")]
    Compiled(CompiledRead),
    Reply(Reply),
    #[cfg(feature = "account-modules")]
    Module(u64, exact_plan::Value),
    #[cfg(feature = "account-actor")]
    Read(ActorRead, Box<dyn FnOnce(bool)>),
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: crate::Windows>
    AccountDoor<'_, B, D, W>
{
    pub(crate) fn deliver_step(&mut self, capability: &DoorCapability, reply: Delivery) -> Verdict {
        // A lease can become available between samples, before the scheduled pump.
        if cfg!(any(
            feature = "account-modules",
            feature = "account-actor",
            feature = "compiled-streams"
        )) && !self.replies.is_empty()
        {
            self.pump();
        } else {
            self.follow();
        }
        if self.contended {
            self.replies.push((capability.clone(), reply));
            return Verdict::Queued;
        }
        let verdict = self.hand_delivery(capability, reply);
        self.pump();
        verdict
    }

    pub(crate) fn hand_delivery(
        &mut self,
        capability: &DoorCapability,
        reply: Delivery,
    ) -> Verdict {
        #[cfg(feature = "compiled-streams")]
        let compiled = matches!(reply, Delivery::Compiled(_));
        let verdict = self.try_delivery(capability, reply);
        #[cfg(feature = "compiled-streams")]
        if compiled && verdict == Verdict::StaleGeneration {
            self.stale_compiled += 1;
        }
        verdict
    }
}

impl Delivery {
    pub(crate) fn land(self, engine: &mut AccountEngine, cap: &DoorCapability) -> Verdict {
        #[cfg(feature = "account-actor")]
        if let Some(retired) = cap.retired_actor(engine.navigation_epoch()) {
            if cap.fetch.is_some() {
                return Verdict::StaleGeneration;
            }
            if engine.retry_actor_read(&cap.inner) {
                return Verdict::Accepted;
            }
            return engine.deliver(&cap.inner, retired);
        }
        match self {
            #[cfg(feature = "compiled-streams")]
            Self::Compiled(step) => {
                use exact_engine_api::{CallFailure, CallFailureKind};
                let ticket = &cap.inner;
                let verdict = match step {
                    CompiledRead::Open { lossless } => engine.open_stream_read(ticket, lossless),
                    CompiledRead::Value(sequence, value) => {
                        engine.publish_stream_value_bytes(ticket, sequence, &value)
                    }
                    CompiledRead::Table(sequence, table) => {
                        engine.publish_stream_table(ticket, sequence, &table)
                    }
                    CompiledRead::Bytes(sequence, bytes) => {
                        engine.publish_stream_bytes(ticket, sequence, &bytes)
                    }
                    CompiledRead::Failed(failure) => {
                        return engine.deliver(ticket, Reply::Called(Err(failure)))
                    }
                    CompiledRead::End => return engine.finish_actor_read(ticket),
                };
                let reason = match verdict {
                    Verdict::AppRefused => "This call cannot receive a stream. Return one value.",
                    Verdict::CommitRefused => {
                        "The stream value was refused. Check the resource shape."
                    }
                    _ => return verdict,
                };
                engine.deliver(
                    ticket,
                    Reply::Called(Err(CallFailure::new(CallFailureKind::Unavailable, reason))),
                )
            }
            #[cfg(feature = "account-modules")]
            Self::Module(sequence, value) => {
                engine.publish_module_value(&cap.inner, sequence, value)
            }
            Self::Reply(reply) => {
                #[cfg(feature = "account-actor")]
                if let Some(fetch) = &cap.fetch {
                    return if fetch.owner.strong_count() != 0 && fetch.answer.send(reply).is_ok() {
                        Verdict::Accepted
                    } else {
                        Verdict::StaleGeneration
                    };
                }
                engine.deliver(&cap.inner, reply)
            }
            #[cfg(feature = "account-actor")]
            Self::Read(step, next) => {
                use exact_engine_api::{CallFailure, CallFailureKind};
                let ticket = &cap.inner;
                let verdict = match step {
                    ActorRead::Open => engine.open_actor_read(ticket),
                    ActorRead::Value(sequence, bytes) => exact_plan::Value::from_bytes(&bytes)
                        .map_or(Verdict::AppRefused, |value| {
                            engine.publish_module_value(ticket, sequence, value)
                        }),
                    ActorRead::End => return engine.finish_actor_read(ticket),
                };
                let live =
                    engine.admit(ticket).is_ok() && cap.epoch == Some(engine.navigation_epoch());
                if live && verdict != Verdict::Accepted {
                    engine.deliver(
                        ticket,
                        Reply::Called(Err(CallFailure::new(
                            CallFailureKind::Unavailable,
                            "Invalid actor iterator result",
                        ))),
                    );
                }
                next(live && verdict == Verdict::Accepted);
                verdict
            }
        }
    }
}

#[cfg(feature = "account-actor")]
impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: crate::Windows>
    AccountDoor<'_, B, D, W>
{
    /// Request the next value only after committing this step under the login lease.
    pub fn actor_read(
        &mut self,
        cap: &DoorCapability,
        step: ActorRead,
        next: impl FnOnce(bool) + 'static,
    ) -> Verdict {
        if !cap.is_actor() {
            return Verdict::AppRefused;
        }
        self.deliver_step(cap, Delivery::Read(step, Box::new(next)))
    }

    /// A WebSocket has the same credential scope as a fetch at its HTTP address.
    pub fn open_actor_socket(
        &mut self,
        cap: &DoorCapability,
        url: &str,
        open: impl FnOnce(Option<&str>),
    ) -> Result<(), Unopened> {
        use crate::Engines;
        if !cap.is_actor() || !self.is_live(cap) {
            return Err(Unopened::Retired);
        }
        let mut headers = Vec::new();
        if self.actor_credential(url) {
            let engine = self.stage.asked(&cap.inner).ok_or(Unopened::Retired)?;
            let handle = engine
                .sealed_handle(&self.config.auth.access_secret)
                .ok_or(Unopened::Retired)?;
            headers.push(("Authorization".into(), format!("Bearer {handle}")));
        }
        self.open_window_stream(
            cap.generation(),
            |door| {
                door.stage
                    .asked(&cap.inner)
                    .filter(|e| cap.epoch == Some(e.navigation_epoch()))
            },
            url,
            headers,
            |headers| open(headers.first().map(|(_, value)| value.as_str())),
        )
    }

    pub fn accepts_actor_read(&mut self, cap: &DoorCapability) -> bool {
        self.is_live(cap) && self.admitted(cap)
    }
}
