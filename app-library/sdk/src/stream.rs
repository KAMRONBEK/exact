//! Contract streams (`latest-value` and `every-value`) pushed from compiled app code on any
//! thread, with zero-copy `Table<T>` and `Bytes` handles (LLP 1279 step 5c, LLP 1172.008 E4).

use crate::sync::TrySendError;
use crate::{
    abi, runtime,
    slab::Row,
    table::{AnswerTable, SlabBuf},
    value::{ContractValue, Value},
    Error, Table,
};
use core::marker::PhantomData;
use core::ops::Deref;
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Condvar;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Default bounded capacity for [`EveryStream`] (`every-value` / lossless) streams.
pub const DEFAULT_EVERY_CAPACITY: u32 = 64;

/// Marker type for a `latest-value` stream: overwrites pending values without holding the
/// producer back and commits at most once per display frame.
#[derive(Clone, Copy, Debug)]
pub struct Latest;

/// Marker type for an `every-value` (`lossless`) stream: delivers every sample in order and holds
/// the producer back when the screen's credit window is full.
#[derive(Clone, Copy, Debug)]
pub struct Every;

/// Shorthand for an every-value (lossless, backpressured) Contract stream.
pub type EveryStream<T> = Stream<T, Every>;

/// Immutable shared byte buffer that crosses into Exact as a zero-copy `exact_view` handle.
#[derive(Clone)]
pub struct Bytes(Arc<SlabBuf>);

impl Bytes {
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self(Arc::new(SlabBuf::from_raw_bytes(bytes)))
    }

    pub fn as_slice(&self) -> &[u8] {
        self.0.bytes()
    }

    pub(crate) fn into_slab_buf(self) -> Arc<SlabBuf> {
        self.0
    }
}

impl Deref for Bytes {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &[u8] {
        self.0.bytes()
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(v: Vec<u8>) -> Self {
        Self::from_vec(v)
    }
}

impl From<&[u8]> for Bytes {
    fn from(s: &[u8]) -> Self {
        Self::from_vec(s.to_vec())
    }
}

impl core::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Bytes({} B)", self.len())
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl Eq for Bytes {}

/// Converts a Rust value, `Table<R>`, or `Bytes` into a carrier stream sample work payload.
#[doc(hidden)]
pub enum StreamSampleWire {
    Value(Value),
    OwnedView {
        buf: Arc<SlabBuf>,
        is_bytes: bool,
    },
    ExactHandle {
        hold: Arc<crate::table::ExactHold>,
        is_bytes: bool,
    },
}

/// Values that can be pushed through a [`Stream<T, Mode>`].
pub trait StreamPayload: Send + 'static {
    #[doc(hidden)]
    fn into_stream_wire(self) -> StreamSampleWire;
}

impl<T: ContractValue + Send + 'static> StreamPayload for T {
    #[inline]
    fn into_stream_wire(self) -> StreamSampleWire {
        StreamSampleWire::Value(self.to_value())
    }
}

impl<R: Row + 'static> StreamPayload for Table<R> {
    #[inline]
    fn into_stream_wire(self) -> StreamSampleWire {
        match self.into_answer() {
            AnswerTable::Owned(buf) => StreamSampleWire::OwnedView {
                buf,
                is_bytes: false,
            },
            AnswerTable::Exact(hold) => StreamSampleWire::ExactHandle {
                hold,
                is_bytes: false,
            },
        }
    }
}

impl StreamPayload for Bytes {
    #[inline]
    fn into_stream_wire(self) -> StreamSampleWire {
        StreamSampleWire::OwnedView {
            buf: self.into_slab_buf(),
            is_bytes: true,
        }
    }
}

/// Return type accepted from an `async fn` stream handler (`()` or `Result<(), Error>`).
#[doc(hidden)]
pub trait IntoStreamOutcome {
    fn into_stream_outcome(self) -> Result<(), Error>;
}

impl IntoStreamOutcome for () {
    #[inline]
    fn into_stream_outcome(self) -> Result<(), Error> {
        Ok(())
    }
}

impl IntoStreamOutcome for Result<(), Error> {
    #[inline]
    fn into_stream_outcome(self) -> Result<(), Error> {
        self
    }
}

pub(crate) trait StreamSource: Send + Sync {
    /// Drains ready samples into `emit` and returns `true` when the sender closed cleanly and
    /// `EXACT_STREAM_END` should be emitted now.
    fn drain(&self, emit: &mut dyn FnMut(StreamSampleWire)) -> bool;
    /// Replenishes credits for an `every-value` stream.
    fn grant_demand(&self, credits: u32);
    /// Marks the stream closed from the host/screen side (`EXACT_DROPPED` or `close()`).
    fn close_from_host(&self);
}

type Hook = Box<dyn FnOnce() + Send>;

/// Take the list once, then run the callbacks without holding a channel lock.
/// A callback may itself close or drop a sender.
struct CloseHooks(Mutex<Option<Vec<Hook>>>);

impl CloseHooks {
    fn new() -> Self {
        Self(Mutex::new(Some(Vec::new())))
    }

    fn add(&self, hook: Hook) {
        let mut list = self.0.lock().unwrap();
        if let Some(hooks) = list.as_mut() {
            hooks.push(hook);
        } else {
            drop(list);
            hook();
        }
    }

    fn run(&self) {
        let hooks = self.0.lock().unwrap().take();
        for hook in hooks.into_iter().flatten() {
            hook();
        }
    }
}

struct LatestInner<T> {
    pending: Option<T>,
    notified: bool,
    closed_by_host: bool,
    closed_by_sender: bool,
    handles: usize,
}

struct LatestChannel<T> {
    call: u64,
    wake: runtime::StreamWaker,
    hooks: CloseHooks,
    inner: Mutex<LatestInner<T>>,
}

impl<T: StreamPayload> StreamSource for LatestChannel<T> {
    fn drain(&self, emit: &mut dyn FnMut(StreamSampleWire)) -> bool {
        let (item, end) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.notified = false;
            if g.closed_by_host {
                g.pending = None;
                return false;
            }
            let item = g.pending.take();
            let end = g.closed_by_sender && g.pending.is_none();
            (item, end)
        };
        if let Some(val) = item {
            emit(val.into_stream_wire());
        }
        end
    }

    fn grant_demand(&self, _credits: u32) {}

    fn close_from_host(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.closed_by_host = true;
        g.pending = None;
        drop(g);
        self.hooks.run();
    }
}

struct EveryInner<T> {
    queue: VecDeque<T>,
    capacity: usize,
    // Samples at the back that must wait for the screen to return credit.
    waiting: usize,
    credits: usize,
    notified: bool,
    closed_by_host: bool,
    closed_by_sender: bool,
    handles: usize,
    next_waiter: u64,
    waiters: BTreeMap<u64, Waker>,
}

struct EveryChannel<T> {
    recent: bool,
    call: u64,
    wake: runtime::StreamWaker,
    hooks: CloseHooks,
    inner: Mutex<EveryInner<T>>,
    #[cfg(not(target_arch = "wasm32"))]
    space_cv: Condvar,
}

impl<T> EveryChannel<T> {
    fn push_recent(&self, value: T) -> Result<Option<T>, TrySendError<T>> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.closed_by_host || g.closed_by_sender {
            return Err(TrySendError::Closed(value));
        }
        let displaced = if g.queue.len() == g.capacity {
            g.queue.pop_front()
        } else {
            if g.credits == 0 {
                g.waiting += 1;
            } else {
                g.credits -= 1;
            }
            None
        };
        g.queue.push_back(value);
        let notify = !g.notified && g.queue.len() > g.waiting;
        g.notified |= notify;
        drop(g);
        if notify {
            self.wake.wake(self.call);
        }
        Ok(displaced)
    }
}

impl<T: StreamPayload> StreamSource for EveryChannel<T> {
    fn drain(&self, emit: &mut dyn FnMut(StreamSampleWire)) -> bool {
        let (items, end) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.notified = false;
            if g.closed_by_host {
                g.queue.clear();
                return false;
            }
            let ready = g.queue.len() - g.waiting;
            let items: Vec<T> = g.queue.drain(..ready).collect();
            let end = g.closed_by_sender && g.queue.is_empty();
            (items, end)
        };
        for val in items {
            emit(val.into_stream_wire());
        }
        end
    }

    fn grant_demand(&self, credits: u32) {
        let (notify, wakers) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.closed_by_host {
                return;
            }
            let ready = g.waiting.min(credits as usize);
            g.waiting -= ready;
            g.credits = g.credits.saturating_add(credits as usize - ready);
            let notify = ready != 0 && !g.notified;
            g.notified |= notify;
            (notify, std::mem::take(&mut g.waiters).into_values())
        };
        if notify {
            self.wake.wake(self.call);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.space_cv.notify_all();
        for w in wakers {
            w.wake();
        }
    }

    fn close_from_host(&self) {
        let wakers = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.closed_by_host = true;
            g.queue.clear();
            g.waiting = 0;
            std::mem::take(&mut g.waiters).into_values()
        };
        #[cfg(not(target_arch = "wasm32"))]
        self.space_cv.notify_all();
        for w in wakers {
            w.wake();
        }
        self.hooks.run();
    }
}

enum Channel<T> {
    Latest(Arc<LatestChannel<T>>),
    Every(Arc<EveryChannel<T>>),
}

/// Sender handle for a Contract stream (`Stream<Price>` for `latest-value`, or
/// `EveryStream<Tick>` / `Stream<Tick, Every>` for `every-value`).
///
/// `Stream` is `Clone + Send + Sync` and can push values from the library's turn thread or any
/// background OS thread. Dropping the last clone closes the stream cleanly (`EXACT_STREAM_END`).
pub struct Stream<T: StreamPayload, Mode = Latest> {
    channel: Channel<T>,
    _mode: PhantomData<Mode>,
}

// SAFETY: Both `LatestChannel<T>` and `EveryChannel<T>` protect `T: Send` behind a `Mutex`.
unsafe impl<T: StreamPayload, Mode> Send for Stream<T, Mode> {}
unsafe impl<T: StreamPayload, Mode> Sync for Stream<T, Mode> {}

impl<T: StreamPayload, Mode> Clone for Stream<T, Mode> {
    fn clone(&self) -> Self {
        match &self.channel {
            Channel::Latest(ch) => {
                ch.inner.lock().unwrap_or_else(|e| e.into_inner()).handles += 1;
                Self {
                    channel: Channel::Latest(ch.clone()),
                    _mode: PhantomData,
                }
            }
            Channel::Every(ch) => {
                ch.inner.lock().unwrap_or_else(|e| e.into_inner()).handles += 1;
                Self {
                    channel: Channel::Every(ch.clone()),
                    _mode: PhantomData,
                }
            }
        }
    }
}

impl<T: StreamPayload, Mode> Drop for Stream<T, Mode> {
    fn drop(&mut self) {
        self.close_sender(true);
    }
}

impl<T: StreamPayload> Stream<T, Latest> {
    #[doc(hidden)]
    pub fn open_for_current_call() -> Self {
        runtime::current(|rt| {
            let (call, wake) = rt.open_stream_header(abi::stream_kind::LATEST, 1);
            let ch = Arc::new(LatestChannel {
                call,
                wake,
                hooks: CloseHooks::new(),
                inner: Mutex::new(LatestInner {
                    pending: None,
                    notified: false,
                    closed_by_host: false,
                    closed_by_sender: false,
                    handles: 1,
                }),
            });
            rt.register_stream(call, ch.clone());
            Self {
                channel: Channel::Latest(ch),
                _mode: PhantomData,
            }
        })
    }

    /// Pushes `value` immediately from any thread without blocking or allocating a queue node.
    /// If an earlier sample has not yet been taken by the turn thread, `value` replaces it in place.
    #[inline]
    pub fn push(&self, value: T) -> Result<(), Error> {
        match self.try_send(value) {
            Ok(()) => Ok(()),
            Err(TrySendError::Closed(_)) => Err(Error::code("E_CLOSED", "the stream closed")),
            Err(TrySendError::Full(_)) => unreachable!("latest-value streams never fill"),
        }
    }
}

impl<T: StreamPayload> Stream<T, Every> {
    /// Queues the newest sample without blocking. If the buffer is full, returns
    /// the displaced oldest sample. Samples already delivered still use credit.
    pub fn push_recent(&self, value: T) -> Result<Option<T>, TrySendError<T>> {
        let Channel::Every(ch) = &self.channel else {
            unreachable!()
        };
        ch.push_recent(value)
    }

    #[doc(hidden)]
    pub fn open_for_current_call() -> Self {
        Self::open_with_capacity(DEFAULT_EVERY_CAPACITY)
    }

    #[doc(hidden)]
    pub fn open_with_capacity(capacity: u32) -> Self {
        Self::open_queue(capacity, false)
    }

    #[doc(hidden)]
    pub fn open_recent(capacity: u32) -> Self {
        Self::open_queue(capacity, true)
    }

    fn open_queue(capacity: u32, recent: bool) -> Self {
        let cap = capacity.max(1);
        runtime::current(|rt| {
            let (call, wake) = rt.open_stream_header(abi::stream_kind::EVERY, cap);
            let ch = Arc::new(EveryChannel {
                recent,
                call,
                wake,
                hooks: CloseHooks::new(),
                inner: Mutex::new(EveryInner {
                    queue: VecDeque::new(),
                    credits: cap as usize,
                    capacity: cap as usize,
                    waiting: 0,
                    notified: false,
                    closed_by_host: false,
                    closed_by_sender: false,
                    handles: 1,
                    next_waiter: 0,
                    waiters: BTreeMap::new(),
                }),
                #[cfg(not(target_arch = "wasm32"))]
                space_cv: Condvar::new(),
            });
            rt.register_stream(call, ch.clone());
            Self {
                channel: Channel::Every(ch),
                _mode: PhantomData,
            }
        })
    }
}

impl<T: StreamPayload, Mode> Stream<T, Mode> {
    /// Returns `true` once the screen unmounted or the stream was closed.
    pub fn is_closed(&self) -> bool {
        match &self.channel {
            Channel::Latest(ch) => {
                let g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.closed_by_host || g.closed_by_sender
            }
            Channel::Every(ch) => {
                let g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.closed_by_host || g.closed_by_sender
            }
        }
    }

    /// Closes this stream cleanly from the sender side (draining any already-queued values first).
    pub fn close(&self) {
        self.close_sender(false);
    }

    /// Runs once when the host cancels the call or the sender closes.
    pub fn on_close(&self, hook: impl FnOnce() + Send + 'static) {
        match &self.channel {
            Channel::Latest(ch) => ch.hooks.add(Box::new(hook)),
            Channel::Every(ch) => ch.hooks.add(Box::new(hook)),
        }
    }

    fn close_sender(&self, dropped: bool) {
        match &self.channel {
            Channel::Latest(ch) => {
                let notify = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if dropped {
                        g.handles -= 1;
                        if g.handles != 0 {
                            return;
                        }
                    }
                    if g.closed_by_host || g.closed_by_sender {
                        false
                    } else {
                        g.closed_by_sender = true;
                        let was = g.notified;
                        g.notified = true;
                        !was
                    }
                };
                ch.hooks.run();
                if notify {
                    ch.wake.wake(ch.call);
                }
            }
            Channel::Every(ch) => {
                let (notify, wakers) = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if dropped {
                        g.handles -= 1;
                        if g.handles != 0 {
                            return;
                        }
                    }
                    if g.closed_by_host || g.closed_by_sender {
                        (false, Vec::new())
                    } else {
                        g.closed_by_sender = true;
                        let was = g.notified;
                        g.notified = true;
                        (
                            !was,
                            std::mem::take(&mut g.waiters)
                                .into_values()
                                .collect::<Vec<_>>(),
                        )
                    }
                };
                #[cfg(not(target_arch = "wasm32"))]
                ch.space_cv.notify_all();
                for w in wakers {
                    w.wake();
                }
                ch.hooks.run();
                if notify {
                    ch.wake.wake(ch.call);
                }
            }
        }
    }

    /// Attempts to send `value` without waiting.
    ///
    /// For `latest-value` streams, this always succeeds unless closed, overwriting any undelivered
    /// sample in place with zero heap allocations. For `every-value` streams, returns
    /// [`TrySendError::Full`] when the consumer credit window is exhausted.
    /// A loss-tolerant module stream drops the oldest queued value instead.
    #[inline]
    pub fn try_send(&self, value: T) -> Result<(), TrySendError<T>> {
        match &self.channel {
            Channel::Latest(ch) => {
                let notify = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.closed_by_host || g.closed_by_sender {
                        return Err(TrySendError::Closed(value));
                    }
                    g.pending = Some(value);
                    let was = g.notified;
                    g.notified = true;
                    !was
                };
                if notify {
                    ch.wake.wake(ch.call);
                }
                Ok(())
            }
            Channel::Every(ch) if ch.recent => ch.push_recent(value).map(drop),
            Channel::Every(ch) => {
                let notify = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.closed_by_host || g.closed_by_sender {
                        return Err(TrySendError::Closed(value));
                    }
                    if g.credits == 0 {
                        return Err(TrySendError::Full(value));
                    }
                    g.credits -= 1;
                    g.queue.push_back(value);
                    let was = g.notified;
                    g.notified = true;
                    !was
                };
                if notify {
                    ch.wake.wake(ch.call);
                }
                Ok(())
            }
        }
    }

    /// Suspends until there is credit on a lossless stream. Latest-value and
    /// loss-tolerant sends complete immediately.
    pub fn send(&self, value: T) -> impl Future<Output = Result<(), Error>> + '_ {
        SendFuture {
            stream: self,
            value: Some(value),
            waiter_id: None,
        }
    }

    /// Sends from an OS thread. Only lossless sends wait for credit, so on
    /// the turn thread a lossless stream requires `send(..).await` instead.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn send_blocking(&self, value: T) -> Result<(), Error> {
        match &self.channel {
            Channel::Every(ch) if !ch.recent => {
                if runtime::is_turn_thread() {
                    return Err(Error::code(
                        "E_WOULD_DEADLOCK",
                        "send_blocking cannot run on the library turn thread; use send(..).await instead",
                    ));
                }
                let notify = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    while !g.closed_by_host && !g.closed_by_sender && g.credits == 0 {
                        g = ch.space_cv.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                    if g.closed_by_host || g.closed_by_sender {
                        return Err(Error::code("E_CLOSED", "the stream closed"));
                    }
                    g.credits -= 1;
                    g.queue.push_back(value);
                    let was = g.notified;
                    g.notified = true;
                    !was
                };
                if notify {
                    ch.wake.wake(ch.call);
                }
                Ok(())
            }
            _ => self
                .try_send(value)
                .map_err(|_| Error::code("E_CLOSED", "the stream closed")),
        }
    }
}

struct SendFuture<'a, T: StreamPayload, Mode> {
    stream: &'a Stream<T, Mode>,
    value: Option<T>,
    waiter_id: Option<u64>,
}

impl<T: StreamPayload, Mode> Unpin for SendFuture<'_, T, Mode> {}

impl<T: StreamPayload, Mode> Future for SendFuture<'_, T, Mode> {
    type Output = Result<(), Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        match &this.stream.channel {
            Channel::Every(ch) if !ch.recent => {
                let notify = {
                    let mut g = ch.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.closed_by_host || g.closed_by_sender {
                        if let Some(id) = this.waiter_id.take() {
                            g.waiters.remove(&id);
                        }
                        return Poll::Ready(Err(Error::code("E_CLOSED", "the stream closed")));
                    }
                    if g.credits == 0 {
                        let id = match this.waiter_id {
                            Some(id) => id,
                            None => {
                                g.next_waiter = g.next_waiter.wrapping_add(1).max(1);
                                let id = g.next_waiter;
                                this.waiter_id = Some(id);
                                id
                            }
                        };
                        match g.waiters.get_mut(&id) {
                            Some(existing) => {
                                if !existing.will_wake(cx.waker()) {
                                    *existing = cx.waker().clone();
                                }
                            }
                            None => {
                                g.waiters.insert(id, cx.waker().clone());
                            }
                        }
                        return Poll::Pending;
                    }
                    if let Some(id) = this.waiter_id.take() {
                        g.waiters.remove(&id);
                    }
                    g.credits -= 1;
                    g.queue
                        .push_back(this.value.take().expect("polled after ready"));
                    let was = g.notified;
                    g.notified = true;
                    !was
                };
                if notify {
                    ch.wake.wake(ch.call);
                }
                Poll::Ready(Ok(()))
            }
            _ => {
                let val = this.value.take().expect("polled after ready");
                Poll::Ready(
                    this.stream
                        .try_send(val)
                        .map_err(|_| Error::code("E_CLOSED", "the stream closed")),
                )
            }
        }
    }
}

impl<T: StreamPayload, Mode> Drop for SendFuture<'_, T, Mode> {
    fn drop(&mut self) {
        if let (Some(id), Channel::Every(ch)) = (self.waiter_id.take(), &self.stream.channel) {
            ch.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .waiters
                .remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, RawWaker, RawWakerVTable, Waker};

    fn noop_waker() -> Waker {
        unsafe fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        unsafe fn wake(_: *const ()) {}
        unsafe fn wake_by_ref(_: *const ()) {}
        unsafe fn drop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
        // SAFETY: no-op vtable never dereferences the null pointer.
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    fn channel(recent: bool) -> (EveryStream<f64>, Arc<EveryChannel<f64>>) {
        let ch = Arc::new(EveryChannel::<f64> {
            recent,
            call: 1,
            wake: runtime::StreamWaker::noop_for_test(),
            hooks: CloseHooks::new(),
            inner: Mutex::new(EveryInner {
                queue: VecDeque::new(),
                credits: 0,
                capacity: 2,
                waiting: 0,
                notified: false,
                closed_by_host: false,
                closed_by_sender: false,
                handles: 1,
                next_waiter: 0,
                waiters: BTreeMap::new(),
            }),
            #[cfg(not(target_arch = "wasm32"))]
            space_cv: Condvar::new(),
        });
        let stream = Stream::<f64, Every> {
            channel: Channel::Every(ch.clone()),
            _mode: PhantomData,
        };
        (stream, ch)
    }

    #[test]
    fn a_loss_tolerant_sender_never_waits_for_credit() {
        let (stream, ch) = channel(true);
        stream.try_send(1.).unwrap();
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        assert!(matches!(
            pin!(stream.send(2.)).poll(&mut cx),
            Poll::Ready(Ok(()))
        ));
        #[cfg(not(target_arch = "wasm32"))]
        stream.send_blocking(3.).unwrap();
        #[cfg(target_arch = "wasm32")]
        stream.try_send(3.).unwrap();
        assert_eq!(ch.inner.lock().unwrap().queue, [2., 3.]);
    }

    #[test]
    fn recent_keeps_the_last_two_samples_during_a_pause() {
        let (stream, ch) = channel(false);
        for sample in [1., 2., 3.] {
            stream.push_recent(sample).unwrap();
        }
        assert_eq!(ch.inner.lock().unwrap().queue, [2., 3.]);
        stream.close();
        assert!(!ch.drain(&mut |_| panic!("no demand")));
        ch.grant_demand(1);
        let mut delivered = 0;
        assert!(!ch.drain(&mut |_| delivered += 1));
        assert_eq!(delivered, 1);
        ch.grant_demand(1);
        assert!(ch.drain(&mut |_| delivered += 1));
        assert_eq!(delivered, 2);
        assert!(stream.push_recent(4.).is_err());
    }

    #[test]
    fn close_runs_each_hook_once_outside_the_channel_lock() {
        for sender in [true, false] {
            let (stream, ch) = channel(false);
            let (send, recv) = std::sync::mpsc::channel();
            for i in 0..3 {
                let send = send.clone();
                let probe = stream.clone();
                stream.on_close(move || send.send((i, probe.is_closed())).unwrap());
                if i == 1 {
                    if sender {
                        stream.close();
                    } else {
                        ch.close_from_host();
                    }
                }
            }
            ch.close_from_host();
            assert_eq!(
                recv.try_iter().collect::<Vec<_>>(),
                [(0, true), (1, true), (2, true)]
            );
        }
    }

    #[test]
    fn waiting_send_keeps_one_waker_per_future_and_cleans_up_on_drop() {
        let (stream, ch) = channel(false);
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        {
            let mut fut = pin!(stream.send(1.0));
            for _ in 0..1_000 {
                assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
            }
            let count = ch.inner.lock().unwrap().waiters.len();
            assert_eq!(count, 1, "repeated polls must not push duplicate wakers");
        }
        let count_after_drop = ch.inner.lock().unwrap().waiters.len();
        assert_eq!(
            count_after_drop, 0,
            "dropping a waiting send future must remove its waker"
        );
    }
}
