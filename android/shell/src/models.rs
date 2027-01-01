//! One worker channel per mounted Android preview.
use std::sync::{mpsc::Receiver, Arc, Mutex};

/// None clears the place. Some lists the loaded model's animations in seconds.
pub type Reply = Receiver<Result<Option<Vec<(String, f64)>>, String>>;
pub type Worker = Arc<dyn Fn(&str, Option<Vec<u8>>) -> Result<Reply, String> + Send + Sync>;

#[derive(Clone, Default)]
pub struct ModelPort(Arc<Mutex<State>>);

#[derive(Default)]
enum State {
    #[default]
    Waiting,
    Live(Worker),
    Closed,
}

impl ModelPort {
    /// Publish once, after the frame thread has opened the mount.
    pub fn publish(&self, worker: Worker) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*slot, State::Waiting) {
            *slot = State::Live(worker);
        }
    }

    /// A holder may retain its handle while the frame thread is still opening.
    pub fn close(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = State::Closed;
    }

    /// A worker owns its copy so it can wait without holding the view lock.
    pub fn worker(&self) -> Option<Worker> {
        match &*self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            State::Live(worker) => Some(worker.clone()),
            _ => None,
        }
    }
}
