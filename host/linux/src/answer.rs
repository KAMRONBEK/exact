//! Deliver function results, HTTP replies and keyboard input to the session (LLP 1231 D8).

use exact_core_engine::Capability;
use exact_engine_api::{CallFailure, CallFailureKind, FailureKind, Reply};
use exact_plan::Value;
use std::sync::{Arc, Mutex, MutexGuard};

/// What arrived and is not yet delivered.
pub(crate) enum Mail {
    /// The answer to the call with this number.
    Called(u64, Result<Vec<u8>, CallFailure>),
    Fetched(Capability, Reply),
    #[cfg(feature = "loopback-stream")]
    Records(crate::ndjson::Batch),
    /// The stream that this call opened has values.
    #[cfg(any(test, feature = "services"))]
    Sent(u64, Arc<crate::providers::Line>),
    /// What was typed for this field, or nothing if the keyboard was put away.
    Typed(u32, Option<String>),
}

impl Mail {
    fn streamed(&self) -> bool {
        #[cfg(any(test, feature = "services"))]
        if let Self::Sent(..) = self {
            return true;
        }
        false
    }
}

/// The mail of one session, and how to wake the loop that delivers it.
#[derive(Default)]
pub(crate) struct Mailbox {
    mail: Mutex<Vec<Mail>>,
    wake: Mutex<Option<Box<dyn Fn() + Send>>>,
}

/// A lock a panicking thread held is still the mailbox: its contents are whole values.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Mailbox {
    /// What arrived, in order. Without `streams` it stops before the first value of a stream:
    /// a stream's end must stay behind its values, and all that waits has its own wake to come.
    pub(crate) fn take(&self, streams: bool) -> Vec<Mail> {
        let mut mail = held(&self.mail);
        let end = mail.iter().position(|mail| !streams && mail.streamed());
        let end = end.unwrap_or(mail.len());
        mail.drain(..end).collect()
    }

    pub(crate) fn wake_with(&self, wake: Box<dyn Fn() + Send>) {
        *held(&self.wake) = Some(wake);
    }

    pub(crate) fn put(&self, mail: Mail) {
        held(&self.mail).push(mail);
        if let Some(wake) = held(&self.wake).as_ref() {
            wake();
        }
    }
}

/// A pending request keeps its original engine capability, even if the
/// session has moved to another route by the time the response arrives.
pub struct HttpAnswer {
    capability: Option<Capability>,
    /// The milliseconds the request's source allows it, if it declares a `timeout`.
    pub limit: Option<u32>,
    mailbox: std::sync::Weak<Mailbox>,
}

impl HttpAnswer {
    #[cfg(feature = "loopback-stream")]
    pub(crate) fn reporter(&self) -> impl Fn(crate::ndjson::Batch) -> bool + Send + 'static {
        let weak = self.mailbox.clone();
        move |batch| {
            weak.upgrade().is_some_and(|mail| {
                mail.put(Mail::Records(batch));
                true
            })
        }
    }

    pub(crate) fn to(capability: Capability, limit: Option<u32>, mailbox: &Arc<Mailbox>) -> Self {
        Self {
            capability: Some(capability),
            limit,
            mailbox: Arc::downgrade(mailbox),
        }
    }

    pub fn closed(&self) -> bool {
        self.mailbox.strong_count() == 0
    }

    pub fn give(mut self, reply: Reply) {
        self.deliver(reply);
    }

    fn deliver(&mut self, reply: Reply) {
        if let (Some(capability), Some(mail)) = (self.capability.take(), self.mailbox.upgrade()) {
            mail.put(Mail::Fetched(capability, reply));
        }
    }
}

impl Drop for HttpAnswer {
    fn drop(&mut self) {
        if self.capability.is_some() {
            self.deliver(Reply::Failed {
                kind: FailureKind::Refused,
                message: "HTTP provider dropped the request".into(),
            });
        }
    }
}

/// The answer to one call of an app function. Give it once, now or later, from any
/// thread. One dropped without an answer fails its call, so that no call waits for ever.
pub struct Answer {
    call: u64,
    #[cfg(any(test, feature = "services"))]
    pub(crate) activated: bool,
    mailbox: Arc<Mailbox>,
    given: bool,
}

impl Answer {
    /// The key passed to `Calls::cancel` if this call retires before its reply.
    pub fn key(&self) -> u64 {
        self.call
    }

    #[cfg(any(test, feature = "services"))]
    pub(crate) fn mailbox(&self) -> Arc<Mailbox> {
        self.mailbox.clone()
    }

    #[cfg(any(test, feature = "services"))]
    pub(crate) fn discard(mut self) {
        self.given = true;
    }

    pub(crate) fn to(call: u64, mailbox: Arc<Mailbox>) -> Self {
        Self {
            call,
            #[cfg(any(test, feature = "services"))]
            activated: false,
            mailbox,
            given: false,
        }
    }

    /// The function's value, or why it has none.
    pub fn give(self, value: Result<Value, String>) {
        let encoded = value.map(|value| {
            let mut writer = exact_plan::bytes::Writer::default();
            value.encode(&mut writer);
            writer.into_vec()
        });
        self.fail_or(encoded, CallFailureKind::Unavailable);
    }

    pub(crate) fn fail_or(self, value: Result<Vec<u8>, String>, kind: CallFailureKind) {
        self.complete(value.map_err(|message| CallFailure::new(kind, message)));
    }

    pub(crate) fn complete(mut self, reply: Result<Vec<u8>, CallFailure>) {
        self.given = true;
        self.mailbox.put(Mail::Called(self.call, reply));
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if !self.given {
            let message = "the function dropped its answer without giving one".to_string();
            let kind = CallFailureKind::Unavailable;
            let failure = CallFailure::new(kind, message);
            self.mailbox.put(Mail::Called(self.call, Err(failure)));
        }
    }
}

/// The text for one field from the system's keyboard. Give it once the keyboard is put
/// away, from any thread. One dropped without a text is a keyboard put away with none.
pub struct Typed {
    field: u32,
    mailbox: Arc<Mailbox>,
    given: bool,
}

impl Typed {
    pub(crate) fn into(field: u32, mailbox: Arc<Mailbox>) -> Self {
        Self {
            field,
            mailbox,
            given: false,
        }
    }

    /// The text the person left in the keyboard, or `None` if they cancelled.
    pub fn give(mut self, text: Option<String>) {
        self.given = true;
        self.mailbox.put(Mail::Typed(self.field, text));
    }
}

impl Drop for Typed {
    fn drop(&mut self) {
        if !self.given {
            self.mailbox.put(Mail::Typed(self.field, None));
        }
    }
}

/// Each crosses to the thread that does the work.
const _: fn() = || {
    fn crosses<T: Send>() {}
    crosses::<Answer>();
    crosses::<Typed>();
};
