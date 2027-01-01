//! Windows whose engines run on other threads: the order of their edits with the writer stepped
//! by hand, and whole launches over the file store.
use super::*;
use crate::threads::{hear, join, serve, Remote, Said, Tally};
use exact_collection_api::origin::{Edit, OriginWindow};
use exact_collection_api::Cut;
use exact_origin_start::{Door, Ended, Started};
use exact_partition_writer::{NotPosted, Refused, Report};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

const BOUND: Duration = Duration::from_secs(120);

/// A writer that keeps what it gets until the test answers it.
#[derive(Clone, Default)]
struct Slow(Rc<RefCell<VecDeque<CollectionWork<Of<Option<u32>>>>>>);

impl Door<Of<Option<u32>>> for Slow {
    fn post(&self, work: Post<Of<Option<u32>>>) -> Result<(), Box<NotPosted<Of<Option<u32>>>>> {
        let Post::Origin(work) = work else {
            panic!("an origin's work")
        };
        self.0.borrow_mut().push_back(work);
        Ok(())
    }
    fn pumped(&self) {}
    fn close(&self) -> Result<usize, Refused> {
        Ok(0)
    }
}

/// The home with windows A and B open. Each is its session, without an engine.
struct Stepped {
    started: Started<Home<Remote<u32>>, Slow>,
    writer: Slow,
    head: OriginHead,
    /// What A and B are answered.
    answers: Vec<Receiver<Report<u32>>>,
    /// The edits that were committed, by capability.
    saved: Vec<u32>,
}

impl Stepped {
    fn new(seed: Seed) -> Self {
        let plan = CollectionPlan::decode(&envelope(), Admission::Open).unwrap();
        let mut home = Home::new(ExactApp::new(plan.plan().clone()), &plan, 1).unwrap();
        home.seed = seed;
        let writer = Slow::default();
        let mut stepped = Self {
            started: Started::over(home, writer.clone(), mpsc::channel()),
            writer,
            head: OriginHead {
                seq: 0,
                last_op: None,
            },
            answers: Vec::new(),
            saved: Vec::new(),
        };
        let (said, heard) = mpsc::channel();
        for id in [A, B] {
            let (seat, _, (_, answers)) = join(id, stepped.started.engine.app.clone(), &said);
            stepped.answers.push(answers);
            stepped.hear(heard.recv().unwrap());
            // This window never leaves.
            std::mem::forget(seat);
            let (app_id, name) = (APP.into(), "notes".into());
            stepped.release(id, 0, CollectionOp::Open { app_id, name });
            stepped.answer();
        }
        stepped
    }

    fn hear(&mut self, said: Said<u32>) {
        hear(&mut self.started, said);
    }

    fn release(&mut self, id: u64, capability: u32, op: CollectionOp) {
        self.hear(Said::Released(id, CollectionWork { capability, op }));
    }

    /// The edit `capability` of window `id` leaves its engine.
    fn edit(&mut self, id: u64, capability: u32) {
        let edit = Edit {
            collection: 0,
            op: OperationId {
                epoch: 1,
                counter: capability.into(),
            },
            expected_head: self.head,
            writes: Vec::new(),
        };
        self.release(id, capability, CollectionOp::Edit(edit));
    }

    /// The writer answers the oldest work that it has; false when it has none.
    fn answer(&mut self) -> bool {
        let Some(work) = self.writer.0.borrow_mut().pop_front() else {
            return false;
        };
        let reply = match work.op {
            CollectionOp::Open { .. } => CollectionReply::Opened(Ok(self.head)),
            CollectionOp::Edit(edit) => {
                assert_eq!(edit.expected_head, self.head, "the head of a posted edit");
                self.head = OriginHead {
                    seq: self.head.seq + 1,
                    last_op: Some(edit.op),
                };
                self.saved.push(work.capability.inner.unwrap());
                CollectionReply::Edited(EditDelivery::Answer(EditReply::Committed {
                    op: edit.op,
                    head: self.head,
                }))
            }
            CollectionOp::Read { .. } => CollectionReply::Read(Ok(OriginWindow {
                head: self.head,
                rows: std::iter::empty().collect(),
            })),
            _ => panic!("a home posts only an origin's work"),
        };
        self.reply(work.capability, reply);
        true
    }

    fn reply(&mut self, capability: Of<Option<u32>>, reply: CollectionReply) {
        let answer = Answer::Origin { capability, reply };
        let answers = self.started.answers();
        answers.send(Report::Answered(answer)).unwrap();
        self.hear(Said::Wake);
    }
}

/// A's second edit is not released when the writer answers the first one: its thread has not
/// heard the answer yet. B's edit was admitted later and waits for it.
#[test]
fn an_edit_keeps_its_place_until_its_window_releases_it() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut windows = Stepped::new(seed);
        windows.hear(Said::Admitted(A, 2));
        windows.edit(A, 1);
        windows.hear(Said::Admitted(B, 1));
        windows.edit(B, 3);
        while windows.answer() {}
        windows.edit(A, 2);
        while windows.answer() {}
        let saved = windows.saved;
        check(saved == [1, 2, 3], format!("the order is {saved:?}"))
    }
    seeded(scenario, &[Seed::DropsWaiting]);
}

/// A thread ends with one edit at the writer and two that it never released. The one is saved,
/// and B's edit goes on at the head behind it.
#[test]
fn a_window_that_ends_early_does_not_hold_up_the_others() {
    let mut windows = Stepped::new(Seed::None);
    windows.hear(Said::Admitted(A, 3));
    windows.edit(A, 1);
    windows.hear(Said::Admitted(B, 1));
    windows.edit(B, 4);
    let (send, told) = mpsc::channel();
    windows.hear(Said::Left(A, Box::new(move |_| send.send(()).unwrap())));
    told.try_recv()
        .expect("the home lets the window go at once");
    while windows.answer() {}
    assert_eq!(windows.saved, [1, 4]);
    assert_eq!(windows.started.engine.windows.len(), 1);
    assert_eq!(windows.started.engine.unsaved(), 0);
}

/// The writer loses the outcome of an edit whose window has gone. The end of the store reports it,
/// because the window cannot.
#[test]
fn an_edit_lost_after_its_window_left_is_reported_at_the_end() {
    let mut windows = Stepped::new(Seed::None);
    windows.hear(Said::Admitted(A, 1));
    windows.edit(A, 1);
    windows.hear(Said::Left(A, Box::new(|_| ())));
    let work = windows.writer.0.borrow_mut().pop_front().unwrap();
    let CollectionOp::Edit(edit) = work.op else {
        panic!("the edit is at the writer")
    };
    let reply = CollectionReply::Edited(EditDelivery::Reconcile { op: edit.op });
    windows.reply(work.capability, reply);
    let ended = windows.started.end(Duration::ZERO);
    assert_eq!((ended.unsaved, ended.unconfirmed), (1, 1));
}

/// A reads while B's read is at the writer, and again before the first one is posted. Both
/// reads get an answer, so A's end has nothing to wait for.
#[test]
fn a_read_that_a_newer_one_replaces_is_answered() {
    let mut windows = Stepped::new(Seed::None);
    let read = || CollectionOp::Read {
        from: Cut::Low,
        limit: 1,
    };
    windows.release(B, 1, read());
    windows.release(A, 2, read());
    windows.release(A, 3, read());
    while windows.answer() {}
    let answered: Vec<_> = (windows.answers[0].try_iter())
        .filter_map(|report| match report {
            Report::Answered(Answer::Origin {
                capability,
                reply: CollectionReply::Read(rows),
            }) => Some((capability, rows.is_ok())),
            _ => None,
        })
        .collect();
    assert_eq!(answered, [(2, false), (3, true)]);
}

/// Notes on a thread of its own.
struct Seated(Notes, Tally<CollectionCapability>);

impl Collection for Seated {
    type Capability = CollectionCapability;
    fn opening(&mut self) -> Option<CollectionWork<CollectionCapability>> {
        self.0.opening()
    }
    fn take_collection_work(&mut self) -> Vec<CollectionWork<CollectionCapability>> {
        if self.1.reads_again() {
            self.0.read_again();
        }
        self.1.count(self.0.unsaved());
        self.0.take_collection_work()
    }
    fn deliver_collection(&mut self, c: &CollectionCapability, reply: CollectionReply) -> Verdict {
        self.1.settle(&reply);
        self.0.deliver_collection(c, reply)
    }
    fn close_served(&mut self) {}
    fn unsaved(&self) -> usize {
        self.0.unsaved()
    }
    fn unconfirmed(&self) -> usize {
        self.0.unconfirmed()
    }
    fn rollbacks_owed(&self) -> usize {
        self.0.rollbacks_owed()
    }
    fn unstored_replies(&self) -> usize {
        0
    }
    fn unshown_refusals(&self) -> usize {
        0
    }
}

/// What a test asks a window to do.
enum Ask {
    Wake,
    Add(&'static [&'static str]),
    /// Answer once the window has read its store and shows so many notes.
    Shows(usize, Sender<Vec<String>>),
    Close,
}

struct Window {
    ask: Sender<Ask>,
    thread: JoinHandle<Ended>,
}

impl Window {
    fn shows(&self, notes: usize) -> Vec<String> {
        let (send, shown) = mpsc::channel();
        self.ask.send(Ask::Shows(notes, send)).unwrap();
        shown.recv_timeout(BOUND).unwrap()
    }

    fn close(self) -> Ended {
        self.ask.send(Ask::Close).unwrap();
        self.thread.join().unwrap()
    }
}

/// The store's thread of one launch.
struct Store {
    bytes: Vec<u8>,
    app_id: String,
    said: Sender<Said<CollectionCapability>>,
    app: Arc<ExactApp>,
    epoch: Epoch,
    thread: JoinHandle<Ended>,
}

impl Store {
    fn start(path: PathBuf) -> Self {
        let bytes = named();
        let plan = CollectionPlan::decode(&bytes, Admission::Open).unwrap();
        let (app_id, name) = (plan.plan().app_id.clone(), plan.declaration().name.clone());
        let partition = collection_partition(&app_id, &name);
        let app = ExactApp::new(plan.plan().clone());
        let (said, heard) = mpsc::channel();
        let (ready, epoch) = mpsc::channel();
        let (wake, shared) = (said.clone(), app.clone());
        let opened = bytes.clone();
        let thread = std::thread::spawn(move || {
            let mut starting = exact_origin_start::start(
                CollectionLinks::FLAT,
                &opened,
                path,
                move || NativeDirectory::new(partition, Default::default()),
                exact_engine_origin::descriptor,
                BOUND,
                move || drop(wake.send(Said::Wake)),
                move |launched, selected| {
                    let mut home = Home::new(shared, selected.plan(), launched.epoch)?;
                    home.attach(0, Remote::opener(launched.app_id, name));
                    Ok(home)
                },
            )
            .unwrap_or_else(|why| panic!("{}", why.message()));
            let mut started = loop {
                heard.recv_timeout(BOUND).unwrap();
                match starting.pump() {
                    Progress::Waiting(again) => starting = again,
                    Progress::Ready(started) => break started,
                    Progress::Refused(why) => panic!("{}", why.message()),
                }
            };
            started.engine.close(0);
            ready.send(started.engine.epoch()).unwrap();
            serve(started, &heard, BOUND)
        });
        let epoch = epoch.recv_timeout(BOUND).unwrap();
        Self {
            bytes,
            app_id,
            said,
            app,
            epoch,
            thread,
        }
    }

    fn open(&self, id: u64) -> Window {
        let (ask, asked) = mpsc::channel();
        let (said, app, epoch, wake) =
            (self.said.clone(), self.app.clone(), self.epoch, ask.clone());
        let (bytes, app_id) = (self.bytes.clone(), self.app_id.clone());
        let thread = std::thread::spawn(move || {
            let origin = origin(app_id, id, epoch);
            window(id, &bytes, origin, app, &said, wake, &asked)
        });
        Window { ask, thread }
    }

    fn end(self) -> Ended {
        self.said.send(Said::End).unwrap();
        self.thread.join().unwrap()
    }
}

fn origin(app_id: String, id: u64, epoch: Epoch) -> Origin {
    let mut made = ((epoch as u8) << 6) + ((id as u8) << 4);
    Origin {
        app_id,
        epoch,
        draws: Draws::Live(Box::new(move || {
            made += 1;
            [made; 16]
        })),
    }
}

fn window(
    id: u64,
    bytes: &[u8],
    origin: Origin,
    app: Arc<ExactApp>,
    said: &Sender<Said<CollectionCapability>>,
    wake: Sender<Ask>,
    asked: &Receiver<Ask>,
) -> Ended {
    let engine = Collecting::new(bytes, id, Box::new(Fixed), DEFAULT_VIEWPORT, origin);
    let mut notes = Notes(engine.unwrap());
    app.register_window(id, None, {
        let wake = wake.clone();
        move || drop(wake.send(Ask::Wake))
    });
    let (seat, tally, answers) = join(id, app, said);
    notes.0.open("/").unwrap();
    notes.present();
    let mut started = Started::over(Seated(notes, tally), seat, answers);
    started.post_released();
    let mut awaited = Vec::<(usize, Sender<Vec<String>>)>::new();
    while let Ok(ask) = asked.recv_timeout(BOUND) {
        match ask {
            Ask::Wake => drop(started.pump()),
            Ask::Add(titles) => {
                for title in titles {
                    started.engine.0.press("add", title);
                    started.post_released();
                }
            }
            Ask::Shows(notes, tell) => awaited.push((notes, tell)),
            Ask::Close => break,
        }
        let Seated(notes, _) = &started.engine;
        let ready = notes.0.slot("#collection:current:notes") == Some(&Value::Bool(true));
        let titles = notes.titles();
        awaited.retain(|(notes, tell)| {
            let shown = ready && titles.len() == *notes;
            if shown {
                tell.send(titles.clone()).unwrap();
            }
            !shown
        });
    }
    started.end(BOUND)
}

/// Each of two threads adds notes, one window closes while its notes wait, and the next launch
/// shows all of them.
#[test]
fn windows_on_two_threads_save_every_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("data");
    let store = Store::start(path.clone());
    let (a, b) = (store.open(A), store.open(B));
    assert_eq!((a.shows(0).len(), b.shows(0).len()), (0, 0));
    a.ask.send(Ask::Add(&["a1", "a2", "a3"])).unwrap();
    b.ask.send(Ask::Add(&["b1", "b2"])).unwrap();
    let all = a.shows(5);
    assert_eq!(b.shows(5), all);
    a.ask.send(Ask::Add(&["a4", "a5", "a6", "a7"])).unwrap();
    assert_eq!(a.close().unsaved, 0);
    let all = b.shows(9);
    // The last window closes, and then the store.
    b.ask.send(Ask::Add(&["b3"])).unwrap();
    assert_eq!(b.close().unsaved, 0);
    let ended = store.end();
    assert_eq!((ended.unsaved, ended.store_close), (0, None));

    let store = Store::start(path);
    let again = store.open(A);
    let kept = again.shows(10);
    assert!(all.iter().all(|title| kept.contains(title)), "{kept:?}");
    assert!(kept.contains(&"b3".to_owned()), "{kept:?}");
    again.close();
    store.end();
}
