//! Deliver function results, HTTP replies and keyboard input to the session (LLP 1231 D8).

use exact_core_engine::Capability;
use exact_engine_api::{CallFailure, CallFailureKind, FailureKind, Reply};
use exact_plan::Value;
use std::sync::{Arc, Mutex, MutexGuard};

/// What arrived and is not yet delivered.
pub(crate) enum Mail {
    /// The answer to the call with this number.
    Called(u64, Result<Vec<u8>, CallFailure>),
    /// The answer to the call as an IBSL v1 table shared without a copy (LLP 1279 D4).
    #[cfg(feature = "app-code")]
    CalledTable(u64, exact_engine_api::SharedBytes),
    /// A compiled-code stream update or resource refresh (LLP 1279 step 5c).
    #[cfg(feature = "app-code")]
    Compiled(crate::app_code::CompiledMail),
    Fetched(Capability, Reply),
    #[cfg(feature = "loopback-stream")]
    Records(crate::ndjson::Batch),
    /// What this connection of a declared stream reports.
    #[cfg(feature = "event-streams")]
    Streamed(u64, crate::event_streams::Heard),
    /// The stream that this call opened has values.
    #[cfg(any(test, feature = "services"))]
    Sent(u64, Arc<crate::providers::Line>),
    /// The value that this call of app.ts has now.
    #[cfg(all(any(test, feature = "services"), feature = "script-worker"))]
    Read(u64, Read),
    /// The app's data source asks for its live queries to be read again.
    #[cfg(any(feature = "queries", feature = "linked-queries"))]
    Reread,
    /// A person clicked a reminder, which can name a page.
    #[cfg(feature = "reminder-clicks")]
    Reminder(Option<String>),
    #[cfg(feature = "reminder-clicks")]
    ReminderClick(Box<serde_json::Value>),
    /// What was typed on the system's keyboard, or nothing if it was put away.
    Typed(Option<String>),
}

/// One value of a function that returned an async iterator.
#[cfg(all(any(test, feature = "services"), feature = "script-worker"))]
pub(crate) struct Read {
    /// It counts from one.
    pub sequence: u64,
    pub value: Vec<u8>,
    /// Asks the function for its next value, once the page has this one.
    pub next: Box<dyn FnOnce() + Send>,
}

impl Mail {
    #[cfg(feature = "reminder-clicks")]
    pub(crate) fn launch_clicks(mail: &[Self]) -> usize {
        mail.iter()
            .filter(|m| matches!(m, Self::Reminder(_) | Self::ReminderClick(_)))
            .count()
    }

    fn streamed(&self) -> bool {
        #[cfg(feature = "event-streams")]
        if let Self::Streamed(..) = self {
            return true;
        }
        #[cfg(any(test, feature = "services"))]
        if let Self::Sent(..) = self {
            return true;
        }
        #[cfg(feature = "app-code")]
        if let Self::Compiled(mail) = self {
            return mail.streamed();
        }
        #[cfg(all(any(test, feature = "services"), feature = "script-worker"))]
        if let Self::Read(..) = self {
            return true;
        }
        false
    }
}

/// The mail of one session, and how to wake the loop that delivers it.
#[derive(Default)]
pub(crate) struct Mailbox {
    mail: Mutex<Vec<Mail>>,
    #[cfg(feature = "test-receipts")]
    last_error: Mutex<Option<String>>,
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
        // An activation gets a turn of its own. A reply beside it cannot borrow its press.
        #[cfg(feature = "reminder-clicks")]
        let end = match mail[..end]
            .iter()
            .position(|m| matches!(m, Mail::ReminderClick(_)))
        {
            Some(0) => 1,
            Some(before) => before,
            None => end,
        };
        #[cfg(feature = "test-receipts")]
        if let Some(error) = mail[..end].iter().rev().find_map(|m| match m {
            Mail::Called(_, Err(e)) => Some(&e.message),
            _ => None,
        }) {
            *held(&self.last_error) = Some(format!("{error:.256}"));
        }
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

    #[cfg(feature = "app-code")]
    pub(crate) fn put_quiet(&self, mail: Mail) {
        held(&self.mail).push(mail);
    }

    #[cfg(any(
        test,
        feature = "app-code",
        feature = "data-actor",
        feature = "script-worker",
        feature = "services"
    ))]
    pub(crate) fn wake(&self) {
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

    /// Whether nothing waits for the reply: the session ended, or no resource wants the picture.
    pub fn closed(&self) -> bool {
        self.mailbox.strong_count() == 0 || self.picture().is_some_and(|picture| !picture.live())
    }

    pub(crate) fn picture(&self) -> Option<&exact_core_engine::Picture> {
        self.capability.as_ref()?.picture.as_ref()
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
    /// The resource or mutation that the engine issued the call for.
    #[cfg(feature = "script-worker")]
    pub(crate) target: Option<(String, exact_engine_api::Kind)>,
    mailbox: Arc<Mailbox>,
    given: bool,
}

impl Answer {
    /// The key passed to `Calls::cancel` if this call retires before its reply.
    pub fn key(&self) -> u64 {
        self.call
    }

    #[cfg(any(
        test,
        feature = "app-code",
        feature = "services",
        feature = "queries",
        feature = "linked-queries"
    ))]
    pub(crate) fn mailbox(&self) -> &Arc<Mailbox> {
        &self.mailbox
    }

    #[cfg(any(
        test,
        feature = "app-code",
        feature = "services",
        feature = "queries",
        feature = "linked-queries"
    ))]
    pub(crate) fn discard(mut self) {
        self.given = true;
    }

    pub(crate) fn to(call: u64, mailbox: Arc<Mailbox>) -> Self {
        Self {
            call,
            #[cfg(any(test, feature = "services"))]
            activated: false,
            #[cfg(feature = "script-worker")]
            target: None,
            mailbox,
            given: false,
        }
    }

    #[cfg(feature = "script-worker")]
    pub(crate) fn issued_for(mut self, target: String, kind: exact_engine_api::Kind) -> Self {
        self.target = Some((target, kind));
        self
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
        self.complete(value.map_err(|message| {
            // The words that the other hosts give for it (LLP 1172.008.003 D4). A message such as
            // `INVALID_IMAGE` is its own code.
            let named =
                !message.is_empty() && message.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
            let code = match message.starts_with("PermissionDenied: ") {
                true => Some("PermissionDenied".to_owned()),
                false => named.then(|| message.clone()),
            };
            CallFailure::with_source_code(kind, message, code)
        }));
    }

    pub(crate) fn complete(mut self, reply: Result<Vec<u8>, CallFailure>) {
        self.given = true;
        self.mailbox.put(Mail::Called(self.call, reply));
    }

    #[cfg(feature = "app-code")]
    pub(crate) fn complete_quiet(mut self, reply: Result<Vec<u8>, CallFailure>) {
        self.given = true;
        self.mailbox.put_quiet(Mail::Called(self.call, reply));
    }

    #[cfg(feature = "app-code")]
    pub(crate) fn complete_table_quiet(mut self, table: exact_engine_api::SharedBytes) {
        self.given = true;
        self.mailbox.put_quiet(Mail::CalledTable(self.call, table));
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
    mailbox: Arc<Mailbox>,
    given: bool,
}

impl Typed {
    pub(crate) fn into(mailbox: Arc<Mailbox>) -> Self {
        Self {
            mailbox,
            given: false,
        }
    }

    /// The text the person left in the keyboard, or `None` if they cancelled.
    pub fn give(mut self, text: Option<String>) {
        self.given = true;
        self.mailbox.put(Mail::Typed(text));
    }
}

impl Drop for Typed {
    fn drop(&mut self) {
        if !self.given {
            self.mailbox.put(Mail::Typed(None));
        }
    }
}

/// Each crosses to the thread that does the work.
const _: fn() = || {
    fn crosses<T: Send>() {}
    crosses::<Answer>();
    crosses::<Typed>();
};

#[cfg(feature = "reminder-clicks")]
#[test]
fn a_reminder_click_alone_has_the_press() {
    let mail = Mailbox::default();
    mail.put(Mail::Typed(None));
    mail.put(Mail::Reminder(None));
    mail.put(Mail::ReminderClick(Box::new(serde_json::Value::Null)));
    mail.put(Mail::Typed(None));
    let first = mail.take(true);
    assert!(matches!(
        &first[..],
        [Mail::Typed(None), Mail::Reminder(None)]
    ));
    assert_eq!(Mail::launch_clicks(&first), 1);
    let next = mail.take(true);
    assert!(matches!(&next[..], [Mail::ReminderClick(_)]));
    assert_eq!(Mail::launch_clicks(&next), 1);
    assert!(matches!(&mail.take(true)[..], [Mail::Typed(None)]));
}

#[cfg(feature = "test-receipts")]
impl<C: crate::Calls, H: crate::Http> crate::Host<C, H> {
    pub fn last_call_error(&self) -> Option<String> {
        held(&self.mailbox.last_error).clone()
    }
}

#[cfg(feature = "test-receipts")]
#[test]
fn only_a_delivered_batch_changes_the_reported_failure() {
    let mail = Arc::new(Mailbox::default());
    for (key, why) in [(1, "first"), (2, "capture refused")] {
        Answer::to(key, mail.clone()).give(Err(why.into()));
    }
    assert!(held(&mail.last_error).is_none());
    mail.take(true);
    assert_eq!(held(&mail.last_error).as_deref(), Some("capture refused"));
    mail.take(true);
    assert_eq!(held(&mail.last_error).as_deref(), Some("capture refused"));
}
