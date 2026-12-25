//! Connect the shared application worker to GTK packages and collections.
use super::*;
#[cfg(all(feature = "origin", feature = "script"))]
use crate::worker::Request;
#[cfg(feature = "documents")]
pub(super) use crate::worker::Store;
#[cfg(feature = "script")]
pub(super) use crate::worker::Worker;
#[cfg(all(feature = "account", feature = "script"))]
use crate::worker::QUEUE_CAPACITY;
#[cfg(feature = "origin")]
use crate::Answer;
#[cfg(feature = "script")]
use exact_plan::Plan;
#[cfg(all(feature = "account", feature = "script"))]
use std::sync::mpsc::SyncSender;
#[cfg(feature = "origin")]
use std::sync::Arc;

#[cfg(feature = "script")]
pub fn run<const MOTION: bool>() -> Result<(), String> {
    let provider = api::MotionWindow::Script.presenter(MOTION);
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (mut app, plan) =
        bundle.decode(|data| api::script::decode_window::<MOTION>(data, provider))?;
    if dev && !app.dev {
        return Err("Use a development build for --dev".into());
    }
    entry.check(&plan)?;
    let Some(api::Payload::Script(module)) = app.payload.take() else {
        return Err("Missing app.ts module".into());
    };
    windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
        Worker::<false>::open(plan.clone(), module.clone(), None)
    })
}

#[cfg(feature = "origin")]
enum Destination {
    #[cfg(feature = "script")]
    Script(Worker<false>),
    #[cfg(feature = "notifications")]
    Linked(Box<crate::providers::Services>),
}

#[cfg(feature = "origin")]
pub(super) struct CollectionCalls<C> {
    worker: Destination,
    replies: Arc<crate::answer::Mailbox>,
    pending: HashMap<u64, C>,
    next: u64,
}

#[cfg(feature = "origin")]
impl<C> CollectionCalls<C> {
    #[cfg(feature = "script")]
    pub(super) fn open(
        plan: &Plan,
        module: Vec<u8>,
        input: Sender<Action>,
    ) -> Result<Self, String> {
        Ok(Self::attach(
            Worker::open(plan.clone(), module, None)?,
            input,
        ))
    }

    #[cfg(feature = "notifications")]
    pub(super) fn linked(services: crate::providers::Services, input: Sender<Action>) -> Self {
        Self::new(Destination::Linked(Box::new(services)), move || {
            let _ = input.send(Action::Wake);
        })
    }

    #[cfg(feature = "script")]
    fn attach(worker: Worker<false>, input: Sender<Action>) -> Self {
        let live = Arc::downgrade(&worker._owner);
        Self::new(Destination::Script(worker), move || {
            if live.upgrade().is_some() {
                let _ = input.send(Action::Wake);
            }
        })
    }

    fn new(worker: Destination, wake: impl Fn() + Send + 'static) -> Self {
        let replies = Arc::new(crate::answer::Mailbox::default());
        replies.wake_with(Box::new(wake));
        Self {
            worker,
            replies,
            pending: HashMap::new(),
            next: 0,
        }
    }

    pub(super) fn dispatch(&mut self, calls: Vec<exact_engine_api::Call<C>>) {
        for call in calls {
            let id = self.next;
            self.next = id.checked_add(1).expect("application call id exhausted");
            self.pending.insert(id, call.capability);
            let answer = Answer::to(id, self.replies.clone());
            match &mut self.worker {
                #[cfg(feature = "script")]
                Destination::Script(worker) => worker.enqueue(Request {
                    source: call.source,
                    args: call.args,
                    answer,
                }),
                #[cfg(feature = "notifications")]
                Destination::Linked(services) => {
                    use crate::Calls;
                    use exact_plan::Value;
                    match Value::from_bytes(&call.args) {
                        Ok(Value::List(args)) => services.call(&call.source, &args, answer),
                        Ok(arg) => services.call(&call.source, &[arg], answer),
                        Err(e) => answer.give(Err(format!("Invalid collection call: {e:?}"))),
                    }
                }
            }
        }
        #[cfg(feature = "notifications")]
        match &mut self.worker {
            Destination::Linked(services) => crate::Calls::flush_reminders(&mut **services),
            #[cfg(feature = "script")]
            Destination::Script(_) => {}
        }
    }

    pub(super) fn drain(&mut self, mut deliver: impl FnMut(C, exact_engine_api::Reply)) {
        for message in self.replies.take(true) {
            let crate::answer::Mail::Called(id, result) = message else {
                unreachable!("only application calls use this mailbox")
            };
            if let Some(capability) = self.pending.remove(&id) {
                deliver(capability, exact_engine_api::Reply::Called(result));
            }
        }
    }
}

#[cfg(all(feature = "account", feature = "script"))]
mod account;
#[cfg(all(feature = "account", feature = "script"))]
pub(super) use account::AccountCalls;

#[cfg(all(test, feature = "origin", feature = "script"))]
#[path = "script_tests.rs"]
mod tests;
