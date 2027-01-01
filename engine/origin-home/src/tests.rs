//! Notes in several windows over the partition's real writer, stepped by hand, so a test
//! holds an answer as long as it needs. Each scenario passes, and fails under each fault
//! seeded for it.

use super::*;
use exact_engine_api::{
    Acknowledgement, Answered, Engine as _, Event, Metrics, Node, Platform, Question,
    DEFAULT_VIEWPORT,
};
use exact_engine_origin::{Collecting, CollectionCapability, CollectionLinks, Origin};
use exact_origin_start::Progress;
use exact_origin_state::Draws;
use exact_partition_writer::{Answer, Partition, Posted as Post, Step, Writer};
use exact_plan::{collection::Admission, Value};
use exact_store_api::{
    Admission as StoreAdmission, Batch, Durability, Epoch, Range, Refusal, Space, Store,
    StoreDirectory,
};
use exact_store_file_host::{collection_partition, NativeDirectory};
use exact_store_memory::{Directories, Memory};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::Duration;

/// A fault in the home, for a scenario that must notice it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seed {
    None,
    /// Rows past the head at an edit's admission count as holding that edit: here, any rows
    /// that arrive while it is out, as another window's commit asks for them.
    CoveredByStamp,
    /// The writer gets the ids that the engines minted, each counting from one.
    EnginesIds,
    /// Every read is posted, also while one waits.
    StraightReads,
    /// No window is woken.
    Silent,
    /// An edit's answer goes to another window.
    OtherWindow,
    /// Any rows clear the mark that a window is behind.
    ClearsBehind,
    /// The edit admitted last is posted first.
    LastFirst,
    /// A closed window's edits go with it.
    ClosesAtOnce,
    /// The first window that wants rows always reads first.
    NoTurns,
    /// An edit is posted after the writer lost one.
    PostsFenced,
    /// A failure told to a closed window goes no further.
    DeafToClosed,
    /// Rows that another window's commit asked for are asked for again.
    ReadsTwice,
    /// An edit that its engine has not released yet loses its place.
    DropsWaiting,
}

impl Seed {
    pub(super) fn receiver(self, id: u64, reply: &CollectionReply) -> u64 {
        let edited = matches!(reply, CollectionReply::Edited(_));
        match self == Self::OtherWindow && edited {
            true => A + B - id,
            false => id,
        }
    }

    pub(super) fn reorder(self, order: &mut VecDeque<u64>) {
        if self == Self::LastFirst && !order.is_empty() {
            order.rotate_right(1);
        }
    }

    pub(super) fn unreleased(self, waits: bool, order: &mut VecDeque<u64>) {
        if self == Self::DropsWaiting && waits {
            order.pop_front();
        }
    }

    pub(super) fn op(self, home: OperationId, engine: OperationId) -> OperationId {
        match self == Self::EnginesIds {
            true => engine,
            false => home,
        }
    }

    pub(super) fn told(self, told: &mut OriginHead, posted: Option<&Posted>, id: u64) {
        let posted = posted.filter(|posted| posted.window == id);
        if let (Self::CoveredByStamp, Some(posted)) = (self, posted) {
            told.seq += 1;
            told.last_op = Some(posted.own);
        }
    }

    pub(super) fn before_rows<E: Reader>(self, window: &mut Window<E>) {
        match self {
            Self::ClearsBehind => window.behind = None,
            Self::ReadsTwice if window.behind.is_some() => window.engine.read_again(),
            _ => {}
        }
    }
}

const APP: &str = "dev.exact.notes";
const NOTES: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  state draft = ""
  action typeTitle(v: string):
    draft = v
  action add:
    write added = notes.add(Note(title=draft))
  action save(n: Note):
    write saved = notes.set(n.id, title=draft)
  action replace(n: Note):
    write notes.put(Note(id=n.id, title=draft))
  action remove(k: string):
    write notes.remove(k)
  view:
    column:
      input value=draft input=typeTitle aria-label="Title" testId="draft"
      button "Add note" press=add testId="add"
      if failed(added) || failed(saved) || failed(notes):
        text "Something failed." role="status"
      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
            button "Save" press=save(n) testId=`save-${n.title}`
            button "Replace" press=replace(n) testId=`replace-${n.title}`
            button "Remove" press=remove(n.id) testId=`remove-${n.title}`
"#;

fn envelope() -> Vec<u8> {
    let file = contract_syntax::parse(NOTES).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    match contract_lower::lower_with_collection_port(&checked, &analysis, None).unwrap() {
        contract_lower::LoweredPlan::Collection(_, bytes) => bytes,
        contract_lower::LoweredPlan::Ordinary(_) => panic!("the source declares a collection"),
    }
}

/// Notes as an app states its id, which a start asks for.
fn named() -> Vec<u8> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../session/tests/fixtures/origin-notes/app.contract");
    match contract::compile_path_ported(&fixture).unwrap() {
        contract::PortCompiled::Collection(compiled) => compiled.envelope,
        _ => panic!("the fixture declares a collection"),
    }
}

struct Notes(Collecting);

impl Collection for Notes {
    type Capability = CollectionCapability;
    fn opening(&mut self) -> Option<CollectionWork<CollectionCapability>> {
        self.0.opening()
    }
    fn take_collection_work(&mut self) -> Vec<CollectionWork<CollectionCapability>> {
        exact_collection_door::Collections::take_collection_work(&mut self.0)
    }
    fn deliver_collection(&mut self, c: &CollectionCapability, reply: CollectionReply) -> Verdict {
        let verdict = exact_collection_door::Collections::deliver_collection(&mut self.0, c, reply);
        self.present();
        verdict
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

impl Reader for Notes {
    fn read_again(&mut self) {
        self.0.read_again();
    }
}

impl Notes {
    fn present(&mut self) {
        while let Some(revision) = self.0.take_revision().unwrap() {
            let h = revision.header;
            let shown = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(self.0.acknowledge(shown), Verdict::Accepted);
        }
    }

    fn node(&mut self, id: &str) -> Node {
        match self.0.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("find {id}: {other:?}"),
        }
    }

    fn act(&mut self, event: Event) {
        assert_eq!(self.0.post(event), Verdict::Queued);
        assert_eq!(self.0.run(), Verdict::Accepted);
        self.present();
    }

    fn press(&mut self, id: &str, title: &str) {
        let (node, text) = (self.node("draft"), title.into());
        self.act(Event::Text { node, text });
        let node = self.node(id);
        self.act(Event::Press { node });
    }

    fn titles(&self) -> Vec<String> {
        let Some(Value::List(rows)) = self.0.slot("notes") else {
            panic!("the window is a list");
        };
        let title = |row: &Value| match row {
            Value::Record(fields) => fields[1].as_str().unwrap().to_owned(),
            other => panic!("a row: {other:?}"),
        };
        rows.iter().map(title).collect()
    }

    /// The code and the reason of what failed for `subject`: the collection or a named write.
    fn failure(&self, subject: &str) -> Option<(String, String)> {
        match self.0.slot(&format!("#collection:failure:{subject}")) {
            Some(Value::Option(Some(record))) => match &**record {
                Value::Record(fields) => {
                    let text = |at: usize| fields[at].as_str().unwrap().to_owned();
                    Some((text(0), text(2)))
                }
                other => panic!("a failure: {other:?}"),
            },
            Some(Value::Option(None)) => None,
            other => panic!("no failure slot for {subject}: {other:?}"),
        }
    }
}

struct Fixed;
impl Platform for Fixed {
    fn measure(&self, _: &str, size: f32, _: f32) -> Metrics {
        Metrics {
            width: 40.,
            height: size,
            baseline: size,
        }
    }
}

/// A store that fails on request: it loses the answer of a commit it made and does not open
/// again, or it reads no more.
#[derive(Clone, Default)]
struct Losing {
    inner: Rc<Directories>,
    loses: Rc<Cell<bool>>,
    unreadable: Rc<Cell<bool>>,
}

struct Handle {
    inner: Memory,
    loses: Rc<Cell<bool>>,
    unreadable: Rc<Cell<bool>>,
}

impl Handle {
    fn readable(&self) -> Result<&Memory, Refusal> {
        match self.unreadable.get() {
            true => Err(Refusal::HostFailure("the disk is gone".into())),
            false => Ok(&self.inner),
        }
    }
}

impl Losing {
    fn handle(&self, inner: Memory) -> Handle {
        let (loses, unreadable) = (self.loses.clone(), self.unreadable.clone());
        Handle {
            inner,
            loses,
            unreadable,
        }
    }
}

impl StoreDirectory for Losing {
    type Handle = Handle;
    fn open(&self, dir: &Path, epoch: Epoch) -> Result<Handle, Refusal> {
        if self.loses.get() {
            return Err(Refusal::HostFailure("the disk is gone".into()));
        }
        self.inner.open(dir, epoch).map(|inner| self.handle(inner))
    }
    fn open_next(&self, dir: &Path) -> Result<(Handle, Epoch), Refusal> {
        let (inner, epoch) = self.inner.open_next(dir)?;
        Ok((self.handle(inner), epoch))
    }
    fn open_next_when(
        &self,
        dir: &Path,
        admit: &mut StoreAdmission<'_>,
    ) -> Result<Option<(Handle, Epoch)>, Refusal> {
        let opened = self.inner.open_next_when(dir, admit)?;
        Ok(opened.map(|(inner, epoch)| (self.handle(inner), epoch)))
    }
    fn close(&self, store: Handle) -> Result<(), Refusal> {
        self.inner.close(store.inner)
    }
    fn destroy(&self, dir: &Path) -> Result<(), Refusal> {
        self.inner.destroy(dir)
    }
}

impl Store for Handle {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Refusal> {
        self.readable()?.get(key)
    }
    fn get_many(&self, keys: &[&[u8]]) -> Result<Vec<Option<Vec<u8>>>, Refusal> {
        self.readable()?.get_many(keys)
    }
    fn range(
        &self,
        range: Range<'_>,
        visit: &mut dyn FnMut(&[u8], &[u8]) -> bool,
    ) -> Result<(), Refusal> {
        self.readable()?.range(range, visit)
    }
    fn commit(&mut self, batch: &Batch, durability: Durability) -> Result<(), Refusal> {
        self.inner.commit(batch, durability)?;
        match self.loses.get() {
            true => Err(Refusal::HostFailure("the disk is gone".into())),
            false => Ok(()),
        }
    }
    fn maintain(&mut self) -> Result<bool, Refusal> {
        self.inner.maintain()
    }
    fn space(&self) -> Result<Space, Refusal> {
        self.inner.space()
    }
}

type Cap = Of<CollectionCapability>;

const A: u64 = 1;
const B: u64 = 2;
const C: u64 = 3;

/// One launch: a writer, the home of its windows, and the answers held between them.
struct Launch {
    bytes: Vec<u8>,
    home: Home<Notes>,
    writer: Writer<'static, Losing, Cap>,
    directory: Losing,
    held: VecDeque<Answer<Cap>>,
    /// The id and the first title of each edit, in the order the writer took them.
    edits: Vec<(OperationId, String)>,
    /// The reads each window cost the writer.
    reads: BTreeMap<u64, usize>,
    wakes: BTreeMap<u64, Arc<AtomicUsize>>,
}

impl Launch {
    fn new(directory: Losing, seed: Seed) -> Self {
        let bytes = envelope();
        let plan = CollectionPlan::decode(&bytes, Admission::Open).unwrap();
        let schema = exact_engine_origin::descriptor(&plan, APP).unwrap();
        let partition = Partition {
            origin_links: None,
            schema: Box::leak(Box::new(schema)),
            app_id: APP,
            name: "notes",
        };
        let writer = Writer::launch(directory.clone(), Path::new("/notes"), partition).unwrap();
        let app = ExactApp::new(plan.plan().clone());
        let mut home = Home::new(app, &plan, writer.epoch()).unwrap();
        home.seed = seed;
        Self {
            bytes,
            home,
            writer,
            directory,
            held: VecDeque::new(),
            edits: Vec::new(),
            reads: BTreeMap::new(),
            wakes: BTreeMap::new(),
        }
    }

    /// A launch with windows A and B open.
    fn pair(seed: Seed) -> Self {
        let mut launch = Self::new(Losing::default(), seed);
        launch.open(A);
        launch.open(B);
        launch.serve();
        launch
    }

    fn open(&mut self, id: u64) {
        let mut made = (id as u8) << 5;
        let origin = Origin {
            app_id: APP.into(),
            epoch: self.writer.epoch(),
            draws: Draws::Live(Box::new(move || {
                made += 1;
                [made; 16]
            })),
        };
        let engine = Collecting::new(&self.bytes, id, Box::new(Fixed), DEFAULT_VIEWPORT, origin);
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake = wakes.clone();
        self.wakes.insert(id, wakes);
        self.home.app.register_window(id, None, move || {
            wake.fetch_add(1, Relaxed);
        });
        self.home.attach(id, Notes(engine.unwrap()));
        self.enter(id, |notes| {
            notes.0.open("/").unwrap();
            notes.present();
        });
    }

    /// Call into a window as a host does: the released work is posted after the call.
    fn enter<T>(&mut self, id: u64, call: impl FnOnce(&mut Notes) -> T) -> T {
        let answer = call(self.home.engine(id).expect("an open window"));
        self.post();
        answer
    }

    fn press(&mut self, id: u64, button: &str, title: &str) {
        self.enter(id, |notes| notes.press(button, title));
    }

    fn add(&mut self, id: u64, title: &str) {
        self.press(id, "add", title);
    }

    fn post(&mut self) {
        for work in self.home.take_collection_work() {
            match &work.op {
                CollectionOp::Edit(edit) => {
                    self.edits.push((edit.op, format!("{:?}", edit.writes)));
                }
                CollectionOp::Read { .. } => {
                    *self.reads.entry(work.capability.window).or_default() += 1;
                }
                _ => {}
            }
            let replaced = self.writer.post(Post::Origin(work)).expect("a free slot");
            self.held.extend(replaced);
        }
    }

    /// Let the writer answer one posted piece of work, if one is posted, and hold it.
    fn step(&mut self) -> bool {
        loop {
            match self.writer.step() {
                Step::Answered(answer) => {
                    self.held.push_back(answer);
                    return true;
                }
                Step::Ran | Step::Owed => {}
                Step::Waiting | Step::Idle => return false,
            }
        }
    }

    /// Deliver the held answer `at`, then post what it released.
    fn deliver(&mut self, at: usize) -> Verdict {
        let held = self.held.remove(at).expect("a held answer");
        let Answer::Origin { capability, reply } = held else {
            panic!("an origin's answer")
        };
        let verdict = self.home.deliver_collection(&capability, reply);
        self.post();
        verdict
    }

    /// Deliver and step until the writer has nothing left; false when that takes too long.
    fn serve(&mut self) -> bool {
        for _ in 0..200 {
            if self.held.is_empty() && !self.step() {
                return true;
            }
            self.deliver(0);
        }
        false
    }

    fn notes(&self, id: u64) -> &Notes {
        self.home.window(id).expect("an open window")
    }

    fn titles(&self, id: u64) -> Vec<String> {
        self.notes(id).titles()
    }

    fn wakes(&self, id: u64) -> usize {
        self.wakes[&id].load(Relaxed)
    }

    /// Each window shows `titles`, and each edit has its outcome.
    fn settled(&self, titles: &[&str]) -> Result<(), String> {
        for (id, window) in self.home.windows.iter().filter(|(_, w)| !w.closed) {
            let shown = window.engine.titles();
            check(shown == titles, format!("window {id} shows {shown:?}"))?;
        }
        let unsaved = self.home.unsaved();
        check(unsaved == 0, format!("{unsaved} edits have no outcome"))
    }
}

fn check(holds: bool, or: impl Into<String>) -> Result<(), String> {
    holds.then_some(()).ok_or(or.into())
}

/// The failure a window learns when the writer needs recovery.
fn recovery(failure: Option<(String, String)>) -> Result<(), String> {
    let named = failure.as_ref().map(|(_, reason)| reason.as_str());
    check(named == Some("RecoveryRequired"), format!("{failure:?}"))
}

/// Run `scenario` as it is and with each fault, which must break it.
fn seeded(scenario: fn(Seed) -> Result<(), String>, faults: &[Seed]) {
    scenario(Seed::None).unwrap();
    for fault in faults {
        let missed = scenario(*fault).is_ok();
        assert!(!missed, "{fault:?} is not noticed");
    }
}

/// A1's answer is held while A admits A2 and B admits B1.
#[test]
fn edits_are_saved_in_the_order_they_were_admitted() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.add(A, "a1");
        launch.step();
        launch.add(A, "a2");
        launch.add(B, "b1");
        check(launch.serve(), "it does not end")?;
        let order: Vec<_> = ["a1", "a2", "b1"]
            .iter()
            .map(|title| launch.edits.iter().position(|(_, w)| w.contains(title)))
            .collect();
        check(order == [Some(0), Some(1), Some(2)], format!("{order:?}"))?;
        launch.settled(&["a1", "a2", "b1"])
    }
    seeded(scenario, &[Seed::LastFirst, Seed::OtherWindow]);
}

/// B's commit comes between the admission of A's edit and its answer: A keeps its edit on
/// screen until the store answers it, as a commit or as a refusal.
#[test]
fn another_windows_commit_does_not_stand_for_an_edit() {
    fn committed(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.add(B, "b1");
        launch.add(A, "a1");
        launch.step();
        launch.deliver(0);
        // The writer reads for A before it runs A's edit.
        launch.step();
        launch.deliver(0);
        let shown = launch.titles(A);
        check(shown == ["a1", "b1"], format!("A shows {shown:?}"))?;
        let unsaved = launch.notes(A).unsaved();
        check(unsaved == 1, format!("{unsaved} edits of A wait"))?;
        check(launch.serve(), "it does not end")?;
        launch.settled(&["a1", "b1"])
    }
    fn refused(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.add(A, "note");
        launch.serve();
        launch.press(B, "remove-note", "");
        launch.press(A, "save-note", "renamed");
        check(launch.serve(), "it does not end")?;
        let failure = launch.notes(A).failure("saved");
        let named = failure.as_ref().map(|(_, reason)| reason.as_str());
        check(named == Some("KeyMissing"), format!("{failure:?}"))?;
        launch.settled(&[])
    }
    seeded(committed, &[Seed::CoveredByStamp]);
    seeded(refused, &[Seed::CoveredByStamp]);
}

#[test]
fn edits_of_both_windows_settle_around_a_refused_one() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.add(A, "x");
        launch.serve();
        launch.add(A, "a1");
        launch.press(B, "remove-x", "");
        launch.press(A, "save-x", "lost");
        launch.add(B, "b1");
        launch.press(A, "save-a1", "a2");
        check(launch.serve(), "it does not end")?;
        launch.settled(&["a2", "b1"])
    }
    seeded(scenario, &[Seed::OtherWindow]);
}

/// Windows edit, close and open while answers are held at random. At the end each shows
/// what a window that opens then reads from the store.
#[test]
fn any_interleaving_ends_with_every_window_at_the_store() {
    fn scenario(seed: Seed) -> Result<(), String> {
        for run in 1..=24 {
            let mut state = run * 0x9e37_79b9_u64;
            let mut below = |n: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % n as u64) as usize
            };
            let mut launch = Launch::pair(seed);
            let (mut open, mut made) = (vec![A, B], 0);
            for _ in 0..60 {
                let id = open[below(open.len())];
                match below(8) {
                    0..=2 if launch.notes(id).unsaved() < 6 => {
                        made += 1;
                        let (title, shown) = (format!("n{made}"), launch.titles(id));
                        let button = match shown.is_empty() || (made < 9 && below(2) == 0) {
                            true => "add".into(),
                            false => {
                                let action = ["save", "remove"][below(2)];
                                format!("{action}-{}", shown[below(shown.len())])
                            }
                        };
                        launch.press(id, &button, &title);
                    }
                    3 if open.len() > 1 && launch.home.windows.len() < 3 => {
                        open.retain(|other| *other != id);
                        launch.home.close(id);
                        let next = 1 + *launch.wakes.keys().max().unwrap();
                        if next < 7 {
                            launch.open(next);
                            open.push(next);
                        }
                    }
                    4 | 5 => drop(launch.step()),
                    _ if !launch.held.is_empty() => drop(launch.deliver(0)),
                    _ => {}
                }
            }
            let ended = launch.serve();
            check(ended, format!("run {run} does not end"))?;
            let refused = launch.home.unshown;
            launch.open(7);
            launch.serve();
            let stored = launch.titles(7);
            let stored: Vec<_> = stored.iter().map(String::as_str).collect();
            launch.home.unshown = 0;
            let settled = launch.settled(&stored);
            settled.map_err(|why| format!("run {run}, {refused} unshown: {why}"))?;
        }
        Ok(())
    }
    let faults = [Seed::StraightReads, Seed::EnginesIds, Seed::CoveredByStamp];
    seeded(scenario, &faults);
}

/// A `put` from an old copy replaces the whole row, also what another window saved in it.
#[test]
fn a_put_replaces_what_another_window_saved_and_a_set_keeps_it() {
    let mut launch = Launch::pair(Seed::None);
    launch.add(A, "note");
    launch.serve();
    launch.press(A, "replace-note", "from A");
    launch.press(B, "replace-note", "from B");
    assert!(launch.serve());
    launch.settled(&["from B"]).unwrap();
    // A removed row comes back with a put, and does not with a set.
    launch.press(A, "remove-from B", "");
    launch.press(B, "replace-from B", "back");
    assert!(launch.serve());
    launch.settled(&["back"]).unwrap();
    launch.press(A, "remove-back", "");
    launch.press(B, "save-back", "again");
    assert!(launch.serve());
    launch.settled(&[]).unwrap();
}

#[test]
fn a_closed_windows_edits_are_saved() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        for title in ["a1", "a2", "a3"] {
            launch.add(A, title);
        }
        launch.home.close(A);
        let woken = launch.wakes(A);
        check(launch.home.unsaved() == 3, "an edit went with its window")?;
        check(launch.serve(), "it does not end")?;
        check(launch.wakes(A) == woken, "a closed window is woken")?;
        check(launch.home.windows.len() == 1, "its engine stays")?;
        launch.settled(&["a1", "a2", "a3"])
    }
    seeded(scenario, &[Seed::ClosesAtOnce]);
}

/// A closed window shows no refusal, so the count of unsaved edits holds it.
#[test]
fn an_edit_refused_after_its_window_closed_counts_as_unsaved() {
    let mut launch = Launch::pair(Seed::None);
    launch.add(A, "note");
    launch.serve();
    launch.press(B, "remove-note", "");
    launch.press(A, "save-note", "renamed");
    launch.home.close(A);
    assert!(launch.serve());
    assert_eq!(launch.home.unsaved(), 1);
    assert_eq!(launch.titles(B), [""; 0]);
}

/// The store makes A's commit, loses the answer and does not open again.
#[test]
fn a_lost_commit_fails_the_edits_of_every_window_by_name() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.directory.loses.set(true);
        launch.add(A, "a1");
        launch.add(A, "a2");
        launch.add(B, "b1");
        check(launch.serve(), "it does not end")?;
        let posted = launch.edits.len();
        check(posted == 1, format!("{posted} edits reached the writer"))?;
        let unconfirmed = launch.home.unconfirmed();
        check(unconfirmed == 1, format!("{unconfirmed} are unconfirmed"))?;
        check(launch.notes(A).unsaved() == 2, "A's second edit is gone")?;
        recovery(launch.notes(A).failure("notes"))?;
        recovery(launch.notes(B).failure("added"))?;
        recovery(launch.notes(B).failure("notes"))?;
        check(launch.notes(B).unsaved() == 0, "B still waits")?;
        // A window that opens now learns it too.
        launch.open(C);
        check(launch.serve(), "it does not end")?;
        recovery(launch.notes(C).failure("notes"))
    }
    seeded(scenario, &[Seed::PostsFenced]);
}

/// The read of a window fails after the window closed: the others learn it all the same.
#[test]
fn a_read_that_failed_for_a_closed_window_reaches_the_others_by_name() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.enter(A, Notes::read_again);
        launch.home.close(A);
        launch.directory.unreadable.set(true);
        check(launch.serve(), "it does not end")?;
        recovery(launch.notes(B).failure("notes"))?;
        launch.add(B, "b1");
        check(launch.serve(), "it does not end")?;
        check(launch.edits.is_empty(), "an edit reached the writer")
    }
    seeded(scenario, &[Seed::DeafToClosed]);
}

/// The host closes while an edit is lost: what the home refuses then is counted.
#[test]
fn an_edit_refused_while_the_app_ends_counts_as_unsaved() {
    let mut launch = Launch::pair(Seed::None);
    launch.directory.loses.set(true);
    launch.add(A, "a1");
    launch.add(B, "b1");
    launch.home.close_served();
    assert!(launch.serve());
    assert_eq!((launch.home.unsaved(), launch.home.unconfirmed()), (2, 1));
}

/// Operation ids stay distinct while the writer lives, and after it: its epoch is in them.
#[test]
fn no_window_repeats_an_operation_id() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.add(A, "a1");
        launch.serve();
        launch.home.close(A);
        launch.open(C);
        launch.add(B, "b1");
        launch.serve();
        launch.add(C, "c1");
        check(launch.serve(), "it does not end")?;
        launch.settled(&["a1", "b1", "c1"])?;
        let (directory, mut edits) = (launch.directory.clone(), launch.edits);
        launch.writer.close().unwrap();

        let mut launch = Launch::new(directory, seed);
        launch.open(A);
        launch.open(B);
        launch.serve();
        launch.settled(&["a1", "b1", "c1"])?;
        launch.press(B, "remove-b1", "");
        check(launch.serve(), "it does not end")?;
        launch.settled(&["a1", "c1"])?;
        edits.extend(launch.edits);
        let ids: BTreeSet<_> = edits.iter().map(|(op, _)| (op.epoch, op.counter)).collect();
        check(ids.len() == edits.len(), "an operation id is repeated")
    }
    seeded(scenario, &[Seed::EnginesIds]);
}

/// One commit makes the other windows read; the writer holds one read at a time.
#[test]
fn a_commit_reaches_every_window_and_wakes_it() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.open(C);
        launch.serve();
        let woken = [A, B, C].map(|id| launch.wakes(id));
        launch.add(C, "c1");
        check(launch.serve(), "it does not end")?;
        launch.settled(&["c1"])?;
        for (id, before) in [A, B, C].into_iter().zip(woken) {
            let failure = launch.notes(id).failure("notes");
            check(failure.is_none(), format!("window {id}: {failure:?}"))?;
            let woken = launch.wakes(id) > before;
            check(woken, format!("window {id} is not woken"))?;
        }
        Ok(())
    }
    seeded(scenario, &[Seed::StraightReads, Seed::Silent]);
}

/// Three commits while a read of C holds up the others cost B one read, as one commit does.
#[test]
fn commits_cost_every_other_window_one_read() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        launch.open(C);
        launch.serve();
        for commits in [1, 3] {
            let before = launch.reads.clone();
            launch.enter(C, Notes::read_again);
            launch.step();
            for edit in 0..commits {
                launch.add(A, &format!("a{commits}{edit}"));
                launch.step();
                launch.deliver(1);
            }
            check(launch.serve(), "it does not end")?;
            let cost = |id| launch.reads[&id] - before[&id];
            check(cost(B) == 1, format!("B reads {} times", cost(B)))?;
            check(cost(C) == 2, format!("C reads {} times", cost(C)))?;
        }
        launch.settled(&["a10", "a30", "a31", "a32"])
    }
    seeded(scenario, &[Seed::ReadsTwice]);
}

/// A read that ran before a commit is delivered after that commit's answer.
#[test]
fn late_rows_do_not_end_the_wait_for_newer_ones() {
    fn scenario(seed: Seed) -> Result<(), String> {
        for reader in [A, B] {
            let mut launch = Launch::pair(seed);
            // The reader's own demand runs first, then the commit of the edit behind it.
            launch.enter(reader, Notes::read_again);
            launch.add(A, "a1");
            launch.step();
            launch.step();
            launch.deliver(1);
            launch.deliver(0);
            let shown = launch.titles(A);
            check(shown == ["a1"], format!("A shows {shown:?}"))?;
            check(launch.serve(), "it does not end")?;
            launch.settled(&["a1"])?;
        }
        Ok(())
    }
    seeded(scenario, &[Seed::ClearsBehind]);
}

/// A saves again after each answer. B's rows follow while it does.
#[test]
fn a_busy_window_does_not_hold_up_the_rows_of_another() {
    fn scenario(seed: Seed) -> Result<(), String> {
        let mut launch = Launch::pair(seed);
        let mut added = 0;
        for _ in 0..24 {
            while launch.notes(A).unsaved() < 2 {
                added += 1;
                launch.add(A, &format!("a{added:02}"));
            }
            launch.enter(A, Notes::read_again);
            launch.step();
            launch.deliver(0);
        }
        let shown = launch.titles(B).len();
        check(shown + 4 >= added, format!("B shows {shown} of {added}"))
    }
    seeded(scenario, &[Seed::NoTurns]);
}

/// C opens while A keeps the writer busy. A host shows C as soon as its rows are there.
#[test]
fn a_windows_rows_land_whatever_another_waits_for() {
    let mut launch = Launch::pair(Seed::None);
    launch.add(A, "a");
    assert!(launch.serve());
    launch.open(C);
    let mut waited = 0;
    while !launch.home.read_landed(C) {
        assert_eq!(launch.titles(C), [""; 0]);
        waited += 1;
        assert!(waited < 24, "the rows of C never land");
        launch.enter(A, Notes::read_again);
        launch.step();
        launch.deliver(0);
    }
    assert_eq!(launch.titles(C), ["a"]);
    assert!(waited > 1 && !launch.home.read_landed(A));
}

#[test]
fn a_collection_that_a_source_serves_has_no_home() {
    let source = r#"type Product = {
  id: number,
  title: string,
}
source products() -> Product[]:
  url "https://products.example/items"
collection items: Product key id from products():
  order (id)
component Products:
  view:
    column:
      list virtualized=true height=384 estimated-item-height=48:
        for item in items:
          text item.title height=48
"#;
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let lowered = contract_lower::lower_with_collection_port(&checked, &analysis, None).unwrap();
    let contract_lower::LoweredPlan::Collection(_, bytes) = lowered else {
        panic!("the source declares a collection")
    };
    let plan = CollectionPlan::decode(&bytes, Admission::Open).unwrap();
    let refused = Home::<Notes>::new(ExactApp::new(plan.plan().clone()), &plan, 1).err();
    assert!(refused.unwrap().contains("one window"));
}

/// The start, the pump and the end of one engine serve a home: a worker's thread, the file
/// store, and an end that saves what both windows still have queued.
#[test]
fn a_start_opens_two_windows_and_its_end_saves_their_edits() {
    const BOUND: Duration = Duration::from_secs(120);
    let bytes = named();
    let plan = CollectionPlan::decode(&bytes, Admission::Open).unwrap();
    let (app_id, name) = (plan.plan().app_id.clone(), plan.declaration().name.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("data");
    for launch in 0u8..2 {
        let (wake, wakes) = mpsc::channel();
        let partition = collection_partition(&app_id, &name);
        let (opened, engine) = (bytes.clone(), app_id.clone());
        let window = move |id: u64, epoch: Epoch| {
            let mut made = (launch << 6) + ((id as u8) << 4);
            let origin = Origin {
                app_id: engine.clone(),
                epoch,
                draws: Draws::Live(Box::new(move || {
                    made += 1;
                    [made; 16]
                })),
            };
            Notes(Collecting::new(&opened, id, Box::new(Fixed), DEFAULT_VIEWPORT, origin).unwrap())
        };
        let first = window.clone();
        let mut starting = exact_origin_start::start(
            CollectionLinks::FLAT,
            &bytes,
            path.clone(),
            move || NativeDirectory::new(partition, Default::default()),
            exact_engine_origin::descriptor,
            BOUND,
            move || {
                let _ = wake.send(());
            },
            move |launched, selected| {
                let plan = selected.plan();
                let app = ExactApp::new(plan.plan().clone());
                let mut home = Home::new(app, plan, launched.epoch)?;
                home.attach(A, first(A, launched.epoch));
                Ok(home)
            },
        )
        .unwrap_or_else(|why| panic!("{}", why.message()));
        let mut started = loop {
            wakes.recv_timeout(BOUND).unwrap();
            match starting.pump() {
                Progress::Waiting(again) => starting = again,
                Progress::Ready(started) => break started,
                Progress::Refused(why) => panic!("{}", why.message()),
            }
        };
        let epoch = started.engine.epoch();
        started.engine.attach(B, window(B, epoch));
        for id in [A, B] {
            let notes = started.engine.engine(id).unwrap();
            notes.0.open("/").unwrap();
            notes.present();
            started.post_released();
        }
        while started.outstanding > 0 {
            wakes.recv_timeout(BOUND).unwrap();
            started.pump();
        }
        let shown = |home: &Home<Notes>, id| home.window(id).unwrap().titles();
        let kept: &[&str] = if launch == 0 {
            &[]
        } else {
            &["a1", "a2", "b1"]
        };
        assert_eq!(shown(&started.engine, A), kept);
        assert_eq!(shown(&started.engine, B), kept);
        if launch == 0 {
            for (id, title) in [(A, "a1"), (B, "b1"), (A, "a2")] {
                started.engine.engine(id).unwrap().press("add", title);
                started.post_released();
            }
        }
        let ended = started.end(BOUND);
        assert_eq!((ended.unsaved, ended.store_close), (0, None));
    }
}

#[path = "threads_tests.rs"]
mod threads;
