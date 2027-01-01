//! Hands voice operations to the audio thread without a lock or an allocation.
use crate::mixer::{Record, WORDS};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// More operations than the 256 waiting voices of a session need for a start and an end each.
const RECORDS: usize = 1024;

struct Ring {
    words: Box<[AtomicU64]>,
    read: AtomicUsize,
    written: AtomicUsize,
}

pub struct Sender(Arc<Ring>);
pub struct Receiver(Arc<Ring>);

pub fn ring() -> (Sender, Receiver) {
    let ring = Arc::new(Ring {
        words: (0..RECORDS * WORDS).map(|_| AtomicU64::new(0)).collect(),
        read: AtomicUsize::new(0),
        written: AtomicUsize::new(0),
    });
    (Sender(ring.clone()), Receiver(ring))
}

impl Ring {
    fn slot(&self, at: usize) -> &[AtomicU64] {
        &self.words[at % RECORDS * WORDS..][..WORDS]
    }

    fn is_empty(&self) -> bool {
        self.written.load(Ordering::Acquire) == self.read.load(Ordering::Acquire)
    }
}

impl Sender {
    /// False if the ring is full.
    pub fn send(&mut self, record: Record) -> bool {
        let at = self.0.written.load(Ordering::Relaxed);
        if at - self.0.read.load(Ordering::Acquire) == RECORDS {
            return false;
        }
        for (slot, word) in self.0.slot(at).iter().zip(record) {
            slot.store(word, Ordering::Relaxed);
        }
        self.0.written.store(at + 1, Ordering::Release);
        true
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Receiver {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn receive(&mut self) -> Option<Record> {
        let at = self.0.read.load(Ordering::Relaxed);
        if at == self.0.written.load(Ordering::Acquire) {
            return None;
        }
        let slot = self.0.slot(at);
        let record = std::array::from_fn(|i| slot[i].load(Ordering::Relaxed));
        self.0.read.store(at + 1, Ordering::Release);
        Some(record)
    }
}
