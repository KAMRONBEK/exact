//! The first frame can settle before the worker has loaded the revision (LLP 1199 D3).
use super::{c_void, mpsc, Request, Worker};

#[derive(Default)]
pub(super) enum Opening {
    #[default]
    New,
    Waiting(mpsc::Receiver<bool>),
    Finished(bool),
}

impl Opening {
    // Queue this after transport and library setup, before any calls that might wait on a server.
    pub(super) fn begin(&mut self, requests: &mpsc::Sender<Request>) {
        if matches!(self, Self::New) {
            let (send, receive) = mpsc::channel();
            let _ = requests.send(Request::Opened(send));
            *self = Self::Waiting(receive);
        }
    }

    fn status(&mut self) -> i32 {
        let opened = match self {
            Self::New => return 0,
            Self::Waiting(receive) => match receive.try_recv() {
                Ok(ok) => ok,
                Err(mpsc::TryRecvError::Empty) => return 0,
                Err(mpsc::TryRecvError::Disconnected) => false,
            },
            Self::Finished(ok) => *ok,
        };
        *self = Self::Finished(opened);
        if opened {
            1
        } else {
            -1
        }
    }
}

/// Zero while opening, one on success and minus one on refusal.
/// # Safety
/// The main thread has exclusive access to this session's live worker.
#[no_mangle]
pub unsafe extern "C" fn exact_phone_open_status(raw: *mut c_void) -> i32 {
    (*raw.cast::<Worker>()).opening.status()
}
