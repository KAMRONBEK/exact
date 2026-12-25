//! The values that a provider's stream sends to the page (LLP 1271.008 D8).
use super::{complete, converted, Json, Session};
use crate::answer::{Mail, Mailbox};
use exact_module_schema::StreamContract;
use exact_plan::Value;
use std::{
    collections::VecDeque,
    marker::PhantomData,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Condvar, Mutex, MutexGuard},
};

#[derive(Default)]
struct State {
    waiting: VecDeque<Json>,
    /// How many values the page has taken.
    taken: u64,
    last: Option<Json>,
    closed: bool,
    hooks: Vec<Box<dyn FnOnce() + Send>>,
}

/// What a stream's senders and the page share.
pub(crate) struct Line {
    state: Mutex<State>,
    room: Condvar,
    capacity: usize,
    lossless: bool,
    /// The fields of a record, in the page's order.
    fields: Option<Arc<[String]>>,
}

impl Line {
    pub fn new(policy: StreamContract, fields: Option<Arc<[String]>>) -> Self {
        let (capacity, lossless) = match policy {
            StreamContract::LatestValue { .. } => (1, false),
            StreamContract::Lossless { capacity } => (capacity, true),
            StreamContract::LossTolerant { capacity } => (capacity, false),
        };
        Self {
            state: Mutex::default(),
            room: Condvar::new(),
            capacity: capacity.max(1) as usize,
            lossless,
            fields,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The waiting values, and the number of the first since the stream began.
    pub fn take(&self) -> (u64, Vec<Result<Value, String>>) {
        let mut state = self.state();
        let first = state.taken + 1;
        let values = std::mem::take(&mut state.waiting);
        state.taken += values.len() as u64;
        drop(state);
        self.room.notify_all();
        let fields = self.fields.as_deref();
        let values = values.into_iter().map(|value| converted(value, fields));
        (first, values.collect())
    }

    /// The page reads no more. Call it without the session's lock: a hook can drop a sender.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        state.waiting.clear();
        let hooks = std::mem::take(&mut state.hooks);
        drop(state);
        self.room.notify_all();
        for hook in hooks {
            let _ = catch_unwind(AssertUnwindSafe(hook));
        }
    }
}

/// The provider's end of a stream. The last one dropped ends it.
pub(super) struct Output {
    pub line: Arc<Line>,
    pub mailbox: Arc<Mailbox>,
    pub session: Arc<Mutex<Session>>,
    pub key: u64,
}

impl Drop for Output {
    fn drop(&mut self) {
        let last = self.line.state().last.take();
        let last = last.ok_or_else(|| "the stream ended without a value".into());
        complete(&self.session, self.key, last);
    }
}

/// Sends the values of one stream to the page. Keep it in the provider or move it to a thread.
/// The stream ends when its last clone is dropped.
pub struct Sender<T> {
    output: Arc<Output>,
    values: PhantomData<fn(T)>,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self::new(self.output.clone())
    }
}

impl<T> Sender<T> {
    pub(super) fn new(output: Arc<Output>) -> Self {
        let values = PhantomData;
        Self { output, values }
    }

    /// Give the page a value. In a `lossless` stream this waits while the page has as many
    /// values to take as `module.contract` allows. In any other the oldest one gives way.
    /// It fails once the page has closed the stream.
    pub fn send(&self, value: T) -> Result<(), String>
    where
        T: Into<Json>,
    {
        let value = value.into();
        let line = &self.output.line;
        let mut state = line.state();
        while line.lossless && !state.closed && state.waiting.len() == line.capacity {
            state = line.room.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        if state.closed {
            return Err("the page no longer reads this stream".into());
        }
        let told = !state.waiting.is_empty();
        if state.waiting.len() == line.capacity {
            state.waiting.pop_front();
        }
        state.waiting.push_back(value.clone());
        state.last = Some(value);
        drop(state);
        if !told {
            let mail = Mail::Sent(self.output.key, line.clone());
            self.output.mailbox.put(mail);
        }
        Ok(())
    }

    /// Whether the page has closed the stream.
    pub fn closed(&self) -> bool {
        self.output.line.state().closed
    }

    /// Run `hook` when the page closes the stream, or now if it has. Use it to wake a thread that
    /// waits for something else, and return soon: the page waits.
    pub fn on_close(&self, hook: impl FnOnce() + Send + 'static) {
        let mut state = self.output.line.state();
        if !state.closed {
            state.hooks.push(Box::new(hook));
            return;
        }
        drop(state);
        hook();
    }
}

#[cfg(test)]
mod tests;
