//! How a call that goes on after its function has returned answers the session's page
//! (LLP 1172.008.003 D3).
use super::{complete, Json, Session};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

mod shared;
pub(super) use shared::{answer, Reply};

/// The answer that a call still owes. Dropping it fails the call.
pub(super) struct Later {
    session: Option<Arc<Mutex<Session>>>,
    key: u64,
    cancelled: Arc<AtomicBool>,
}

impl Later {
    pub fn new(session: Arc<Mutex<Session>>, key: u64, cancelled: Arc<AtomicBool>) -> Self {
        Self {
            session: Some(session),
            key,
            cancelled,
        }
    }

    fn end(&mut self, result: Result<Json, String>) {
        if let Some(session) = self.session.take() {
            complete(&session, self.key, result);
        }
    }
}

impl Reply for Later {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn give(mut self: Box<Self>, result: Result<Json, String>) {
        self.end(result);
    }
}

impl Drop for Later {
    fn drop(&mut self) {
        self.end(Err("the module gave no answer".into()));
    }
}
