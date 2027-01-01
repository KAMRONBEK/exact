//! Windows whose engines run on threads of their own (LLP 1172.009.001 §2.8).
//!
//! One thread has the home and the writer, and [`serve`] runs it. Each window's thread has its
//! engine in a `Started` of its own, whose door is the window's [`Seat`]. In the home, a
//! [`Remote`] stands for that engine.
use crate::{Home, Reader};
use exact_collection_api::origin::StoreWhy;
use exact_collection_door::{
    CollectionOp, CollectionReply, CollectionWork, EditDelivery, OriginRefusal,
};
use exact_core_engine::ExactApp;
use exact_engine_api::Verdict;
use exact_origin_start::{AsyncClose, Collection, Door, Ended, Started};
use exact_partition_writer::{Answer, NotPosted, Posted, Refused, Report};
use std::cell::Cell;
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

type Left = Box<dyn FnOnce(Result<usize, Refused>) + Send>;

/// What the thread of the home hears. A window is named by its session in the app.
pub enum Said<C> {
    /// The writer has an answer.
    Wake,
    Joined(u64, Line<C>),
    /// The window admitted so many more edits.
    Admitted(u64, usize),
    Released(u64, CollectionWork<C>),
    /// The window's engine is gone. The call runs once the home has let it go.
    Left(u64, Left),
    /// Every window has left.
    End,
}

/// The way from the home to a window's thread.
pub struct Line<C> {
    reports: Sender<Report<C>>,
    again: Arc<AtomicBool>,
    app: Arc<ExactApp>,
    window: u64,
}

/// What the home knows of an engine on another thread.
pub struct Remote<C> {
    line: Option<Line<C>>,
    work: Vec<CollectionWork<Option<C>>>,
    /// Admitted edits without an outcome.
    unsaved: usize,
    /// One of them is released.
    released: bool,
    /// Edits whose outcome was lost after the window left.
    unconfirmed: usize,
}

impl<C> Remote<C> {
    fn new(line: Option<Line<C>>) -> Self {
        Self {
            line,
            work: Vec::new(),
            unsaved: 0,
            released: false,
            unconfirmed: 0,
        }
    }

    /// Opens the store of collection `name` before any window has an engine. Close it once the
    /// start is ready.
    pub fn opener(app_id: String, name: String) -> Self {
        let mut opener = Self::new(None);
        opener.work.push(CollectionWork {
            capability: None,
            op: CollectionOp::Open { app_id, name },
        });
        opener
    }

    /// The engine is gone. An edit that it released can still be saved.
    fn leave(&mut self) {
        self.line = None;
        self.unsaved = usize::from(self.released);
    }
}

impl<C: Clone + Debug + Send + 'static> Collection for Remote<C> {
    /// None for the store's own opening, which no window waits for.
    type Capability = Option<C>;

    fn opening(&mut self) -> Option<CollectionWork<Option<C>>> {
        self.work.pop()
    }

    fn take_collection_work(&mut self) -> Vec<CollectionWork<Option<C>>> {
        std::mem::take(&mut self.work)
    }

    fn deliver_collection(&mut self, to: &Option<C>, reply: CollectionReply) -> Verdict {
        if let CollectionReply::Edited(delivery) = &reply {
            self.released = false;
            let answered = matches!(delivery, EditDelivery::Answer(_));
            self.unsaved -= usize::from(answered);
            self.unconfirmed += usize::from(!answered && self.line.is_none());
        }
        let (Some(line), Some(capability)) = (&self.line, to.clone()) else {
            return Verdict::OwnerGone;
        };
        let answer = Answer::Origin { capability, reply };
        match line.reports.send(Report::Answered(answer)) {
            Ok(()) => Verdict::Accepted,
            Err(_) => Verdict::OwnerGone,
        }
    }

    fn close_served(&mut self) {}

    fn unsaved(&self) -> usize {
        self.unsaved
    }

    // An open window reports what its own engine lost.
    fn unconfirmed(&self) -> usize {
        self.unconfirmed
    }

    fn rollbacks_owed(&self) -> usize {
        0
    }

    fn unstored_replies(&self) -> usize {
        0
    }

    fn unshown_refusals(&self) -> usize {
        0
    }
}

impl<C: Clone + Debug + Send + 'static> Reader for Remote<C> {
    fn read_again(&mut self) {
        if let Some(line) = &self.line {
            line.again.store(true, Ordering::Release);
            line.app.wake_window(line.window);
        }
    }
}

/// Serve the windows until [`Said::End`], then save what is left for up to `wait` and close the
/// writer.
pub fn serve<C, D>(
    mut started: Started<Home<Remote<C>>, D>,
    said: &Receiver<Said<C>>,
    wait: Duration,
) -> Ended
where
    C: Clone + Debug + Send + 'static,
    D: Door<<Home<Remote<C>> as Collection>::Capability>,
{
    loop {
        match said.recv() {
            Ok(Said::End) | Err(_) => return started.end(wait),
            Ok(said) => hear(&mut started, said),
        }
    }
}

pub(crate) fn hear<C, D>(started: &mut Started<Home<Remote<C>>, D>, said: Said<C>)
where
    C: Clone + Debug + Send + 'static,
    D: Door<<Home<Remote<C>> as Collection>::Capability>,
{
    let home = &mut started.engine;
    match said {
        Said::Wake => drop(started.pump()),
        Said::Joined(id, line) => home.attach(id, Remote::new(Some(line))),
        Said::Admitted(id, edits) => {
            if let Some(window) = home.engine(id) {
                window.unsaved += edits;
            }
        }
        Said::Released(id, CollectionWork { capability, op }) => {
            // A newer read takes the place of one that was not posted. The window counts an
            // answer for each.
            let unposted = (home.windows.get_mut(&id))
                .filter(|_| matches!(op, CollectionOp::Read { .. }))
                .and_then(|window| window.read.take());
            if let Some(window) = home.engine(id) {
                if let Some(old) = unposted {
                    let why = OriginRefusal::Store(StoreWhy::RetryWhenAvailable);
                    window.deliver_collection(&old.capability, CollectionReply::Read(Err(why)));
                }
                window.released |= matches!(op, CollectionOp::Edit(_));
                let capability = Some(capability);
                window.work.push(CollectionWork { capability, op });
            }
            started.post_released();
        }
        Said::Left(id, left) => {
            if let Some(window) = home.engine(id) {
                window.leave();
            }
            home.close(id);
            started.post_released();
            left(Ok(0));
        }
        Said::End => {}
    }
}

/// Where a window's thread posts the work of its engine. Dropping it leaves the home.
pub struct Seat<C> {
    window: u64,
    home: Sender<Said<C>>,
    left: Cell<bool>,
}

/// Tells the home what a window's engine admits, and the engine when to read.
pub struct Tally<C> {
    window: u64,
    home: Sender<Said<C>>,
    again: Arc<AtomicBool>,
    /// Edits without an outcome, as the home has heard.
    unsaved: usize,
}

/// The two ends of a window's answers.
pub type Answers<C> = (Sender<Report<C>>, Receiver<Report<C>>);

/// Join the home that hears `home`. `window` is a new session, whose engine is attached to `app`
/// before it opens: the home wakes it there.
pub fn join<C>(
    window: u64,
    app: Arc<ExactApp>,
    home: &Sender<Said<C>>,
) -> (Seat<C>, Tally<C>, Answers<C>) {
    let (send, reports) = mpsc::channel();
    let again = Arc::<AtomicBool>::default();
    let line = Line {
        reports: send.clone(),
        again: again.clone(),
        app,
        window,
    };
    // A home that ended gives back the first work.
    let _ = home.send(Said::Joined(window, line));
    let seat = Seat {
        window,
        home: home.clone(),
        left: Cell::new(false),
    };
    let tally = Tally {
        window,
        home: home.clone(),
        again,
        unsaved: 0,
    };
    (seat, tally, (send, reports))
}

impl<C> Tally<C> {
    /// Whether the engine is to read its rows again. Ask this, and then give the count, before
    /// each time that the engine's work is taken.
    pub fn reads_again(&self) -> bool {
        self.again.swap(false, Ordering::AcqRel)
    }

    /// Tell the home what the engine admitted: it now has `unsaved` edits without an outcome.
    pub fn count(&mut self, unsaved: usize) {
        let admitted = unsaved.saturating_sub(self.unsaved);
        self.unsaved = unsaved;
        if admitted > 0 {
            let _ = self.home.send(Said::Admitted(self.window, admitted));
        }
    }

    /// The engine is about to hear `reply`.
    pub fn settle(&mut self, reply: &CollectionReply) {
        let settles = matches!(reply, CollectionReply::Edited(EditDelivery::Answer(_)));
        self.unsaved -= usize::from(settles);
    }
}

impl<C> Seat<C> {
    fn leave(&self, left: Left) {
        if self.left.replace(true) {
            return left(Ok(0));
        }
        if let Err(back) = self.home.send(Said::Left(self.window, left)) {
            let Said::Left(_, left) = back.0 else {
                unreachable!("the message comes back as it was")
            };
            left(Err(Refused::Ended));
        }
    }
}

impl<C: Send + 'static> Door<C> for Seat<C> {
    fn post(&self, work: Posted<C>) -> Result<(), Box<NotPosted<C>>> {
        let Posted::Origin(work) = work else {
            unreachable!("a home admits only an origin collection")
        };
        let Err(back) = self.home.send(Said::Released(self.window, work)) else {
            return Ok(());
        };
        let Said::Released(_, work) = back.0 else {
            unreachable!("the message comes back as it was")
        };
        Err(Box::new(NotPosted {
            why: Refused::Ended,
            work: Posted::Origin(work),
        }))
    }

    // The home wakes the window for each answer.
    fn pumped(&self) {}

    fn close(&self) -> Result<usize, Refused> {
        let (send, left) = mpsc::channel();
        self.leave(Box::new(move |result| drop(send.send(result))));
        left.recv().unwrap_or(Err(Refused::Ended))
    }
}

impl<C: Send + 'static> AsyncClose for Seat<C> {
    fn detach_on_drop(&mut self) {}

    fn worker_ended(&self) -> bool {
        false
    }

    fn begin_close(&mut self, closed: impl FnOnce(Result<usize, Refused>) + Send + 'static) {
        self.leave(Box::new(closed));
    }
}

impl<C> Drop for Seat<C> {
    fn drop(&mut self) {
        self.leave(Box::new(|_| ()));
    }
}
