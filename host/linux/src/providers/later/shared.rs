use super::Json;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::mpsc::{sync_channel, Receiver},
    thread,
};

/// The host's side of one call. A call whose reply is dropped has failed.
pub trait Reply: Send {
    fn cancelled(&self) -> bool;
    fn give(self: Box<Self>, result: Result<Json, String>);
}

/// Give `reply` what `work` returns on a thread of its own. The function of the call returns this
/// `Err`, which the host does not read.
pub fn answer<T: Into<Json>>(
    reply: Box<dyn Reply>,
    work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    dispatch(reply, |receiver| {
        let run = move || {
            let Ok(reply) = receiver.recv() else { return };
            let result = guarded(|| work(&|| reply.cancelled()).map(Into::into));
            reply.give(result);
        };
        let thread = thread::Builder::new().name("module call".into());
        thread.spawn(run)
    });
    Err("the answer comes later".into())
}

pub fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("provider panicked".into()))
}

/// Keep the reply until the thread starts. Dropping it with an unstarted closure would hide
/// the system's error behind the fallback for a missing answer.
pub fn dispatch(
    reply: Box<dyn Reply>,
    spawn: impl FnOnce(Receiver<Box<dyn Reply>>) -> std::io::Result<thread::JoinHandle<()>>,
) {
    let (sender, receiver) = sync_channel(1);
    match spawn(receiver) {
        Ok(_) => {
            let _ = sender.send(reply);
        }
        Err(error) => reply.give(Err(error.to_string())),
    }
}
