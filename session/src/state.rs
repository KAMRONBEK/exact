//! What a session holds, and how each request changes it.
//!
//! The journal has one entry per turn the engine recorded, in order: the external event
//! that caused it, with what the turn record leaves out (a delivery's reply). Between turns
//! come the host's presentation calls and the session's edits to the app. A checkpoint is
//! a prefix of both. Reopening one builds a fresh engine from the app as the session opened
//! it and replays the prefix; replay must give the same turn records.
use crate::api::{self, Answer, Code, Mount, Op, Refused, Revisions, Until};
use crate::Carries;
mod between;
mod layout;
mod reads;
mod reminders;
mod replay;
mod replies;
#[path = "selection.rs"]
mod selection;
pub(crate) mod streams;
mod style;
mod window;
use crate::abandoned::{Abandoned, AbandonedStore};
use between::{Between, SourceEdit};
use exact_engine_api::{
    Answered, Arrival, CallFailure, CapabilityInfo, Cause, Deadlines, Engine, Event, Question,
    Reply, Ticket, Turn, Verdict, Work,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
pub(crate) use window::account_change;
pub(crate) type Seen = Work<CapabilityInfo>;
/// Navigation resets and login changes independently retire a session actor.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ActorEpoch {
    navigation: u64,
    account: u64,
}
pub(crate) const CALL: &str = "call";
/// The release's answer route survives verification of the same release on reopen.
pub(crate) struct Asked {
    pub epoch: u64,
    pub ticket: Ticket,
    pub issued: crate::carried::Issued,
    pub source: String,
    pub args: Vec<u8>,
    pub saved: Option<Reply>,
}
#[derive(Clone, Debug)]
enum Entry {
    Open(String),
    Event(Event, Option<Arrival>),
    SecureInput,
    Clock(Box<exact_engine_api::ClockFiring>),
    /// `None`: the turn was a delivery the session did not make, so it cannot replay it.
    Deliver(Ticket, Option<Reply>),
    Stream(Ticket, exact_core_engine::StreamTurn),
    StreamChange,
    /// An edit the engine recorded as a turn; the session replays its own between turns.
    Edit,
}
impl Entry {
    fn digest(&self, prefix: u64) -> u64 {
        // Checkpoint identity depends on the replay input, independent of its ingress reading.
        match self {
            Self::Event(event, _) => crate::digest_fmt(prefix, format_args!("Event({event:?})")),
            Self::Clock(f) => crate::digest_fmt(
                prefix,
                format_args!(
                    "Clock(ClockFiring {{ arm: {:?}, now_ms: {:?}, step: {:?}, live: {:?} }})",
                    f.arm, f.now_ms, f.step, f.live
                ),
            ),
            entry => crate::digest_fmt(prefix, format_args!("{entry:?}")),
        }
    }
}
/// Every capability the engine released, with its work, and the work not yet answered or
/// cancelled.
struct Books<C> {
    held: BTreeMap<Ticket, (C, Seen)>,
    outstanding: BTreeSet<Ticket>,
    retired: BTreeSet<Ticket>,
}
impl<C: Clone> Books<C> {
    fn new() -> Self {
        Self {
            held: BTreeMap::new(),
            outstanding: BTreeSet::new(),
            retired: BTreeSet::new(),
        }
    }
    /// Take what the engine released and cancelled since the last take: its HTTP work, its
    /// cancellations and the tickets of its calls.
    fn take<E: Carries<Capability = C>>(
        &mut self,
        engine: &mut E,
        generation: Option<u64>,
        mut out: Option<(&mut Vec<Seen>, &mut Vec<Ticket>, &mut Vec<Ticket>)>,
    ) {
        let info = |capability: &C| {
            let mut info = E::info(capability);
            if let Some(generation) = generation {
                info.generation = generation;
            }
            info
        };
        for work in engine.take_work() {
            let info = info(&work.capability);
            let seen = Work {
                capability: info.clone(),
                target: work.target,
                method: work.method,
                url: work.url,
                headers: work.headers,
                body: work.body,
                forced: work.forced,
                cacheable: work.cacheable,
            };
            if let Some((released, _, _)) = &mut out {
                released.push(seen.clone());
            }
            self.held.insert(info.ticket, (work.capability, seen));
            self.outstanding.insert(info.ticket);
        }
        for call in engine.take_calls() {
            let info = info(&call.capability);
            let seen = Work {
                capability: info.clone(),
                target: call.target,
                method: CALL.into(),
                url: call.source,
                headers: vec![],
                body: call.args,
                forced: false,
                cacheable: false,
            };
            self.held.insert(info.ticket, (call.capability, seen));
            self.outstanding.insert(info.ticket);
            if let Some((_, _, calls)) = &mut out {
                calls.push(info.ticket);
            }
        }
        let cancelled = engine.take_cancelled();
        for &t in &cancelled {
            if self.outstanding.remove(&t) {
                self.retired.insert(t);
            }
        }
        if let Some((_, out_cancelled, _)) = out {
            out_cancelled.extend(cancelled);
        }
    }
    fn is_call(&self, t: &Ticket) -> bool {
        self.held
            .get(t)
            .is_some_and(|(_, seen)| seen.method == CALL)
    }
    /// HTTP work not yet answered or cancelled; a call is the carrier's to answer.
    fn outstanding(&self) -> Vec<Seen> {
        self.requests(self.outstanding.iter())
    }

    fn requests<'a>(&self, tickets: impl Iterator<Item = &'a Ticket>) -> Vec<Seen> {
        tickets
            .filter(|t| !self.is_call(t))
            .map(|t| self.held[t].1.clone())
            .collect()
    }
}
/// A mount's plan node and optional shared use occupy one key. The low word is
/// zero for a plain node. The wire record is projected when a reader asks for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct MountKey {
    address: u64,
    keys: Vec<String>,
}

fn step_between(count: &mut u64, digest: &mut u64, (at_turn, record): &(usize, Between)) {
    if matches!(record, Between::Reread | Between::RereadAccount) {
        *digest = crate::digest_fmt(*digest, format_args!("{at_turn} reread"));
    } else if let Some(op) = record.call() {
        *count += u64::from(matches!(op, Op::Studio { .. }));
        *digest = crate::digest_fmt(*digest, format_args!("{:?}", (at_turn, op)));
    }
}

/// What one journal entry mounted and unmounted, and whether it ended its request.
pub(super) type Mounts = (Vec<MountKey>, Vec<MountKey>, bool);

fn delta(before: &[MountKey], now: &[MountKey]) -> Mounts {
    let (mut add, mut del, mut i, mut j) = (Vec::new(), Vec::new(), 0, 0);
    if before != now {
        while i < before.len() && j < now.len() {
            if before[i] < now[j] {
                del.push(before[i].clone());
                i += 1;
            } else if before[i] > now[j] {
                add.push(now[j].clone());
                j += 1;
            } else {
                (i, j) = (i + 1, j + 1);
            }
        }
        del.extend_from_slice(&before[i..]);
        add.extend_from_slice(&now[j..]);
    }
    (add, del, true)
}

impl MountKey {
    pub(super) fn new(site: u64, use_id: Option<u32>, keys: Vec<String>) -> Self {
        let site = u32::try_from(site).expect("a mounted plan node has a u32 ordinal");
        let use_id = use_id.map_or(0, |id| {
            id.checked_add(1).expect("a plan has fewer than 2^32 uses")
        });
        Self {
            address: (u64::from(site) << 32) | u64::from(use_id),
            keys,
        }
    }

    pub(super) fn record(self) -> Mount {
        Mount {
            site: self.address >> 32,
            use_id: (self.address as u32).checked_sub(1),
            keys: self.keys,
        }
    }
}

#[derive(Clone)]
enum TrackedFile {
    /// Bytes before the session's first edit and after its last edit.
    UnchangedOutside { opened: Vec<u8>, written: Vec<u8> },
    /// Modified outside the session after a session edit; rolling back to the
    /// opening bytes would erase external edits.
    ExternallyChanged,
}

pub(crate) struct State<E: Engine> {
    pub(super) board: Option<exact_studio::Board>,
    pub(super) board_generation: std::cell::Cell<u64>,
    pub(super) board_config: Option<(PathBuf, exact_session_host::Hosts)>,
    pub(super) engine: E,
    state_schema: Option<String>,
    make: Box<dyn Fn() -> Result<E, String>>,
    journal: Vec<Entry>,
    /// Entries between turns restore the presentation, viewport and edits that a turn saw.
    pub(super) between: Vec<(usize, Between)>,
    /// The app's design file, which edits write; `None` when the session acts for no app
    /// directory, and so cannot rebuild an app it edited.
    pub(super) design: Option<PathBuf>,
    /// The design file's bytes before the session's first edit and after its last.
    pub(super) kept: Option<(Vec<u8>, Vec<u8>)>,
    /// The app's directory, whose Contract files typed edits write.
    pub(super) app: Option<PathBuf>,
    /// How the session compiles the app.
    pub(super) mode: crate::test_driver::CompileMode,
    /// The tracked bytes of each file that a typed edit wrote.
    typed: BTreeMap<PathBuf, TrackedFile>,
    selection: selection::History,
    pub(super) authored: std::cell::OnceCell<Option<Result<crate::authored::Sources, String>>>,
    source_shifts: Vec<(usize, crate::authored::Shift)>,
    edit_serial: u64,
    /// Hook invoked during replay just before compiling a fresh engine (used by tests to
    /// simulate an external file mutation racing replay).
    #[cfg(test)]
    pub(super) before_replay: Option<Box<dyn Fn()>>,
    #[cfg(test)]
    ignore_cursor: bool,
    #[cfg(test)]
    run_refused_input: bool,
    /// `digests[n]`: of the journal's first `n` entries, how many moved the session, and
    /// their digest. Replay sees refused commits too. A refused input that spent a
    /// timer advances the checkpoint with the firing (LLP 1172.005 E12).
    digests: Vec<(u64, u64)>,
    /// Turn, call cursor, event count and digest. Both journals only grow until a reopen.
    between_cache: std::cell::Cell<Option<(usize, usize, u64, u64)>>,
    books: Books<E::Capability>,
    #[cfg(test)]
    restore_generation: Option<u64>,
    abandoned: AbandonedStore,
    legacy_reoffered: BTreeSet<Ticket>,
    legacy_offers: BTreeSet<Ticket>,
    #[cfg(test)]
    generation_seed: Option<tests::GenerationSeed>,
    #[cfg(test)]
    authorization_counts: std::cell::Cell<[usize; 4]>,
    #[cfg(test)]
    pub(super) selection_work: std::cell::Cell<[usize; 3]>,
    #[cfg(test)]
    pub(super) seed_selection_rescan: bool,
    /// Released and cancelled since an engine client's last take.
    work: Vec<Seen>,
    test_work: Option<Vec<Seen>>,
    /// Where an authored test keeps the `restore` states between its launches.
    pub(crate) test_window: Option<std::sync::Arc<crate::test_driver::Settings>>,
    streams: BTreeMap<Ticket, streams::Subscription>,
    /// Each stream that a function of `app.ts` read: the call of the function, the source of the
    /// stream and its arguments.
    reads: Vec<(Ticket, String, Vec<u8>)>,
    /// A test's time, and the subscriptions that started at it.
    stream_starts: (f64, u32),
    reminders: Option<Box<reminders::Queue>>,
    browsers: BTreeSet<Ticket>,
    withheld: BTreeSet<Ticket>,
    /// Calls that `app.ts` has not answered.
    scripted: BTreeSet<Ticket>,
    /// Calls that were ever in `scripted`.
    waited: BTreeSet<Ticket>,
    /// The numbers of the requests that `app.ts` waits for.
    requests: BTreeSet<u64>,
    /// When the next timer of the session actor is due.
    script_timer: Option<f64>,
    /// The unanswered calls of the session actor: the epoch each was asked in, and its source.
    actor_calls: BTreeMap<Ticket, (ActorEpoch, String)>,
    asking: Option<replies::Asking>,
    /// The session was rebuilt, so the functions of `app.ts` that run belong to its past.
    pub(crate) restarted: bool,
    sends: crate::test_faults::DeferredSends,
    held_replies: crate::test_faults::DeferredReplies,
    /// Whether the last sign-in or sign-out that landed left somebody signed in, until the
    /// test's credentials follow it.
    account_change: Option<bool>,
    /// Incremented whenever sign-in, sign-out, or a changed `exactAccount` answer changes the
    /// active account so compiled libraries close and reopen fresh.
    account_epoch: u64,
    last_account: Option<(String, String)>,
    /// Replies that a test released and the session has not delivered yet.
    released: std::collections::VecDeque<crate::test_faults::Ready>,
    /// Held until the next data wait after `before data` or `burst`.
    deferred: Option<replies::Deferred>,
    pending_failures: Option<Result<Vec<api::TestFailure>, String>>,
    cancelled: Vec<Ticket>,
    /// The session's name, which qualifies its tickets for `why`.
    name: String,
    /// `revisions[n]`: the revisions when the journal's entry `n` was taken; `seen` now.
    revisions: Vec<Revisions>,
    /// `mounts[n]`: the nodes journal entry `n` mounted and unmounted, and whether it ended
    /// the request its scene change is cited to; `shown` the scene now.
    pub(super) mounts: Vec<Mounts>,
    shown: Vec<MountKey>,
    seen: Revisions,
    /// Calls released and not yet handed to the carrier.
    asked: Vec<Ticket>,
    dispatched_calls: BTreeSet<Ticket>,
    /// Outcomes received outside a restored prefix, kept for a call already dispatched.
    saved_calls: BTreeMap<Ticket, Reply>,
    #[cfg(test)]
    pub(super) seed: Option<crate::calls_tests::Seed>,
}
impl<E: Carries + crate::Resolved + crate::Provenance> State<E> {
    #[cfg(test)]
    pub fn new(
        engine: E,
        make: Box<dyn Fn() -> Result<E, String>>,
        app: Option<&Path>,
        name: String,
    ) -> Self {
        let mut state = Self::with_lazy_sources(engine, make, app, name);
        state.read_sources();
        state
    }

    /// Read the sources of the session's portable preview.
    pub(super) fn read_sources(&mut self) {
        self.authored = self.preview_sources().into();
    }

    pub(super) fn preview_sources(&self) -> Option<Result<crate::authored::Sources, String>> {
        let app = self.app.as_deref()?;
        Some(crate::authored::Sources::read(app, self.mode.platform()))
    }

    /// Verification and tests only need source snapshots when resolving declarations.
    pub fn with_lazy_sources(
        engine: E,
        make: Box<dyn Fn() -> Result<E, String>>,
        app: Option<&Path>,
        name: String,
    ) -> Self {
        Self {
            board: None,
            board_generation: std::cell::Cell::new(0),
            board_config: None,
            engine,
            state_schema: None,
            make,
            journal: vec![],
            between: vec![],
            design: app.and_then(|app| contract::design_path(&app.join("app.contract"))),
            kept: None,
            app: app.map(Path::to_path_buf),
            mode: crate::test_driver::CompileMode::Development,
            typed: BTreeMap::new(),
            selection: Default::default(),
            authored: Default::default(),
            source_shifts: vec![],
            edit_serial: 0,
            #[cfg(test)]
            before_replay: None,
            #[cfg(test)]
            ignore_cursor: false,
            #[cfg(test)]
            run_refused_input: false,
            digests: vec![(0, crate::digest(0, b""))],
            between_cache: Default::default(),
            books: Books::new(),
            #[cfg(test)]
            restore_generation: None,
            abandoned: AbandonedStore::default(),
            legacy_reoffered: BTreeSet::new(),
            legacy_offers: BTreeSet::new(),
            #[cfg(test)]
            generation_seed: None,
            #[cfg(test)]
            authorization_counts: std::cell::Cell::new([0; 4]),
            work: vec![],
            test_work: None,
            test_window: None,
            streams: BTreeMap::new(),
            reads: Vec::new(),
            stream_starts: (0., 0),
            reminders: None,
            browsers: BTreeSet::new(),
            withheld: BTreeSet::new(),
            scripted: BTreeSet::new(),
            waited: BTreeSet::new(),
            requests: BTreeSet::new(),
            script_timer: None,
            actor_calls: BTreeMap::new(),
            asking: None,
            restarted: false,
            sends: Default::default(),
            held_replies: Default::default(),
            account_change: None,
            account_epoch: 0,
            last_account: None,
            released: Default::default(),
            deferred: None,
            pending_failures: None,
            cancelled: vec![],
            name,
            revisions: vec![],
            #[cfg(test)]
            selection_work: std::cell::Cell::new([0; 3]),
            #[cfg(test)]
            seed_selection_rescan: false,
            mounts: vec![],
            shown: Default::default(),
            seen: Revisions::default(),
            asked: vec![],
            dispatched_calls: BTreeSet::new(),
            saved_calls: BTreeMap::new(),
            #[cfg(test)]
            seed: None,
        }
    }
    pub fn turns(&self) -> u64 {
        self.journal.len() as u64
    }
    pub fn checkpoint(&self) -> String {
        self.selection.checkpoint(
            self.checkpoint_parts(self.journal.len(), self.between.len()),
            self.selection.len(),
        )
    }

    fn checkpoint_at(&self, n: usize, cursor: usize) -> String {
        let count = self.selection.before((n, cursor));
        self.selection
            .checkpoint(self.checkpoint_parts(n, cursor), count)
    }

    fn checkpoint_parts(&self, n: usize, cursor: usize) -> (u64, u64) {
        let (moved, at) = self.digests[n];
        let (_, start, mut count, mut digest) = self
            .between_cache
            .get()
            .filter(|&(turn, end, ..)| turn == n && end <= cursor)
            .unwrap_or((n, 0, moved, at));
        for item in &self.between[start..cursor] {
            step_between(&mut count, &mut digest, item);
        }
        if n == self.journal.len() && cursor == self.between.len() {
            self.between_cache.set(Some((n, cursor, count, digest)));
        }
        (count, digest)
    }

    pub fn handle(&mut self, op: Op) -> Result<Answer, Refused> {
        use Op::{Acknowledge, Refuse, TakeRevision};
        match op {
            Op::Studio { op, bounds } => return self.studio(op, bounds),
            Op::SetStyle { .. } => {
                let result = self
                    .set_style(op, None, None)
                    .map(|edit| edit.diff)
                    .map_err(|diagnostic| api::EditRefused {
                        target: diagnostic.id == exact_diag::ids::SESSION_NO_TARGET.name,
                        message: diagnostic.message,
                    });
                return Ok(Answer::StyleSet(result));
            }
            Op::EditStyle {
                host: None,
                test_id,
                property,
                value,
                expect,
            } => {
                let (test_id, selected) = match test_id {
                    Some(test_id) => (test_id, None),
                    None => match self.style_selection() {
                        Ok((label, place)) => (label, Some(place)),
                        Err(diagnostic) => {
                            return Ok(Answer::StyleEdited(Err(Box::new(diagnostic))))
                        }
                    },
                };
                return Ok(Answer::StyleEdited(self.set_style(
                    Op::SetStyle {
                        test_id,
                        property,
                        value,
                    },
                    selected,
                    expect.as_deref(),
                )));
            }
            Op::EditToken { name, value } => return self.edit_token(name, value),
            _ => {}
        }
        let edit = matches!(&op, Op::Sync(Question::SetToken { .. }));
        let host =
            (edit || matches!(&op, Acknowledge(_) | Refuse(_) | TakeRevision)).then(|| op.clone());
        let edit_err = |msg: String| Refused::new(Code::EditRefused, msg);
        let file =
            if edit {
                if self.app.as_ref().is_some_and(|app| {
                    contract::design_path(&app.join("app.contract")) != self.design
                }) {
                    return Err(edit_err(
                        "The selected design changed since launch. Reopen the app before editing."
                            .into(),
                    ));
                }
                self.check_saved_design().map_err(edit_err)?;
                self.design
                    .as_ref()
                    .map(|path| {
                        std::fs::read(path).map_err(|e| {
                            edit_err(format!(
                                "Read {}: {e}. Restore the selected design.",
                                path.display()
                            ))
                        })
                    })
                    .transpose()?
            } else {
                None
            };
        if let (Op::Sync(Question::SetToken { name, value }), Some(bytes)) = (&op, &file) {
            let text = std::str::from_utf8(bytes)
                .map_err(|e| edit_err(format!("Read the selected design as UTF-8: {e}")))?;
            exact_forma::EditNames::parse(text, &contract_lower::forma_vocab())
                .and_then(|names| names.resolve(name).and_then(|target| target.set(value)))
                .map_err(|errors| {
                    edit_err(
                        errors
                            .into_iter()
                            .map(|error| error.message)
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                })?;
        }

        let answer = match op {
            Op::Selection { query, .. } => return Ok(Answer::Selection(self.select(query))),
            Op::Selected { expected, property } => {
                return Ok(Answer::Selected(
                    self.read_selected(&expected, property.as_deref()),
                ));
            }
            Op::PublishedSite(target) => {
                return Ok(Answer::PublishedSite(self.published_site(target)));
            }
            Op::State(read) => Answer::State(self.read_state(&read)),
            Op::TestValue(path) => return Ok(Answer::TestValue(self.read_test_value(&path))),
            Op::TestPreference { .. } | Op::TestViewport(..) => return Ok(self.configure_test(op)),
            Op::TestDeadline => return Ok(Answer::TestDeadline(self.test_schedule())),
            Op::TestMidi(ref action) => {
                if let Err(why) = self.require_test() {
                    return Ok(Answer::TestMidi(Err(why)));
                }
                let result = self.engine.test_midi(action);
                if !matches!(action, crate::api::TestMidi::Sent { .. }) {
                    self.absorb(None);
                    // A refused one can have moved the ports and stopped the sequence.
                    self.journal_call(op);
                }
                return Ok(Answer::TestMidi(result));
            }
            Op::TestClock(step) => {
                Answer::TestClock(self.require_test().and_then(|()| self.advance_test(step)))
            }
            Op::TestSound {
                src,
                at,
                gain,
                ends,
                rate,
                pan,
                by,
            } => {
                return Ok(Answer::TestSound(self.require_test().and_then(|()| {
                    let engine = self.engine.read_engine();
                    let plan = engine.plan();
                    if !plan.sounds.iter().any(|row| plan.str(row.src) == src) {
                        return Err(format!("the app does not declare the sound {src:?}"));
                    }
                    let hits = engine.sound_hits().unwrap_or_default();
                    let close = |expected: Option<f64>, value: f64| {
                        expected.is_none_or(|n| (n - value).abs() < 1e-6)
                    };
                    Ok(hits.iter().any(|hit| {
                        hit.src == src
                            && close(at, hit.at)
                            && close(gain, hit.gain)
                            && close(ends, hit.ends)
                            && close(rate, hit.rate)
                            && close(pan, hit.pan)
                            // A loop that still plays has not ended in any way.
                            && by.as_ref()
                                .is_none_or(|how| hit.ends.is_finite() && how == hit.by)
                    }))
                })));
            }
            Op::TestTool { name, arguments } => {
                let plan = self.engine.read_engine().plan();
                let args = self
                    .require_test()
                    .and_then(|()| crate::test_driver::tools::arguments(plan, &name, &arguments))
                    .map_err(|why| Refused::new(Code::Malformed, why))?;
                return self.handle(Op::Input(Event::Tool {
                    name,
                    arguments: exact_plan::Value::list(args).to_bytes(),
                }));
            }
            Op::TestToolResult {
                name,
                failed,
                returns,
            } => {
                return Ok(Answer::TestMatches(self.require_test().and_then(|()| {
                    crate::test_driver::tools::check(
                        self.engine.read_engine(),
                        &name,
                        failed,
                        returns.as_deref(),
                    )
                })));
            }
            Op::TestMatches { path, comparison } => {
                return Ok(Answer::TestMatches(
                    self.require_test()
                        .and_then(|()| self.test_matches(&path, &comparison)),
                ));
            }
            Op::TestBurst
            | Op::TestPointerMount { .. }
            | Op::TestGrip(_)
            | Op::TestMenu { .. }
            | Op::TestDismissBrowser
                if self.require_test().is_err() =>
            {
                return Ok(Answer::Verdict(Verdict::AppRefused));
            }
            Op::TestBurst => {
                self.deferred.get_or_insert_default().burst = true;
                return Ok(Answer::Verdict(Verdict::Accepted));
            }
            Op::TestSend { .. } | Op::TestDefer(_) | Op::TestRelease { .. } => {
                return self.hold_replies(op);
            }
            Op::TestPointerMount { node, by } => {
                let engine = self.engine.read_engine();
                return Ok(match engine.pointer_mount(node) {
                    Ok(None) if engine.test_pans(node, by) => self
                        .pan_drag(node, by)
                        .unwrap_or(Answer::TestPointerMount(None)),
                    Ok(None) => self
                        .scroll_drag(node, by)
                        .unwrap_or(Answer::TestPointerMount(None)),
                    Ok(mount) => Answer::TestPointerMount(mount),
                    Err(verdict) => Answer::Verdict(verdict),
                });
            }
            Op::TestGrip(node) => {
                return Ok(Answer::Verdict(
                    match self.engine.read_engine().test_in_grip(node) {
                        true => Verdict::Accepted,
                        false => Verdict::AppRefused,
                    },
                ));
            }
            Op::TestMenu { node, at, scrolled } => {
                return Ok(Answer::TestMenu(self.menu_reach(node, at, scrolled)));
            }
            Op::TestViewMount { node, event } => {
                return Ok(Answer::TestViewMount(self.require_test().and_then(|()| {
                    self.engine.read_engine().view_mount(node, &event)
                })));
            }
            Op::TestDismissBrowser => Answer::Verdict(self.dismiss_browser()),
            Op::TestFailures => return Ok(Answer::TestFailures(self.test_failures())),
            Op::Screen => Answer::Screen(self.engine.screen()),
            Op::ImageNodes => {
                return Ok(Answer::ImageNodes(self.engine.read_engine().image_nodes()))
            }
            Op::Layout(measures) => Answer::Layout(self.layout(&measures)),
            Op::Named(name) => Answer::Named(self.engine.named(&name)),
            Op::ElementActions(node) => Answer::ElementActions(self.engine.element_actions(node)),
            Op::TestName(target) => return Ok(Answer::TestName(self.test_name(&target))),
            Op::TestFocus(target) => return Ok(Answer::TestFocus(self.test_focus(&target))),
            Op::DragOffer(target) => return Ok(Answer::DragOffer(self.drag_formats(&target))),
            Op::Show(target) => return Ok(Answer::Shown(self.show(target))),
            Op::Post(event) => Answer::Verdict(self.engine.post(event)),
            Op::Input(event) => {
                let posted = self.engine.post(event);
                let queued = posted == Verdict::Queued;
                #[cfg(test)]
                let queued = queued || self.run_refused_input;
                Answer::Verdict(if queued { self.engine.run() } else { posted })
            }
            Op::Type { test_id, text } => match self.engine.dispatch_type(&test_id, text) {
                Ok(secure) => Answer::Typed(secure),
                Err(verdict) => Answer::Verdict(verdict),
            },
            Op::Resize(_) => return Ok(self.resize(op)),
            Op::Refuse(shown) => Answer::Verdict(self.engine.refuse(shown)),
            Op::Acknowledge(shown) => Answer::Verdict(self.engine.acknowledge(shown)),
            Op::Run => Answer::Verdict(self.engine.run()),
            Op::Sync(question) => match self.engine.sync(question) {
                Ok(answered) => Answer::Answered(answered),
                Err(verdict) => Answer::Verdict(verdict),
            },
            Op::Answer { capability, reply } => {
                return Ok(Answer::Verdict(self.answer(capability, reply)));
            }
            Op::AnswerReport { capability, reply } => {
                return Ok(Answer::DeliveryReport(
                    self.answer_report(capability, reply),
                ));
            }
            Op::TakeWork => Answer::Work(self.take_work()),
            Op::TakeCancelled => Answer::Tickets(std::mem::take(&mut self.cancelled)),
            Op::TakeRevision => {
                Answer::Revision(self.engine.take_revision().map(|r| r.map(Box::new)))
            }
            Op::Open(url) => {
                let opened = self.engine.open(&url).map_err(Into::into);
                if let Err(refused) = self.open_window() {
                    self.absorb(None);
                    return Err(refused);
                }
                Answer::Opened(opened)
            }
            Op::Url => Answer::Url(self.engine.url()),
            Op::StyleTrace { target, property } => {
                return Ok(Answer::StyleTrace(self.style_trace(&target, &property)));
            }
            Op::Design => {
                let app = self
                    .app
                    .as_deref()
                    .ok_or(Refused::new(Code::Malformed, "the session has no app"))?;
                Answer::Design(
                    exact_session_host::revision(app)
                        .map_err(|e| Refused::new(Code::Malformed, e))?,
                )
            }
            Op::Turns(from) => Answer::Turns(self.engine.turns(from)),
            Op::Progress | Op::RunAs(_) => Answer::Progress(self.progress()),
            Op::Effects { from, reply } => self.effects(from, reply),
            Op::Outstanding => Answer::Work(self.outstanding()),
            Op::Reopen(id) => return self.reopen(&id),
            Op::Record(range) => return self.record(&range).map(Answer::Record),
            Op::Why(subject) => return Ok(Answer::Why(self.why(&subject).map(Box::new))),
            Op::Calls => Answer::Calls(self.calls()),
            Op::Mounted(sites) => Answer::Mounted(self.engine.mounted(&sites)),
            Op::MountedAt(at) => self.locate_mounted(at, "")?,
            Op::MountedAtRevision {
                place,
                source_revision,
            } => self.locate_mounted(place, &source_revision)?,
            Op::Style { test_id, property } => return self.style(&test_id, &property),
            Op::Studio { .. }
            | Op::Wait { .. }
            | Op::StartOpen { .. }
            | Op::StartLiveOpen { .. }
            | Op::Attach(_)
            | Op::WaitHandle { .. }
            | Op::Handles
            | Op::VerifierExecutable { .. }
            | Op::StartVerify(_)
            | Op::Close
            | Op::Host { .. }
            | Op::RequestsBefore { .. }
            | Op::ReopenHost { .. }
            | Op::SetStyle { .. }
            | Op::EditStyle { .. }
            | Op::UndoHost { .. }
            | Op::EditToken { .. }
            | Op::EditHostToken { .. } => {
                unreachable!("the session's loop answers these")
            }
        };
        match (&answer, &host) {
            (Answer::Revision(Ok(Some(r))), _) => self.seen.engine = r.header.revision,
            (Answer::Verdict(Verdict::Accepted), Some(Acknowledge(shown))) => {
                self.seen.presented = shown.revision;
            }
            _ => {}
        }
        self.absorb(None);
        let edited = edit && matches!(answer, Answer::Answered(_));
        if let (true, Some(file), Some(path)) = (edited, file, &self.design) {
            self.kept = Some((
                self.kept.take().map_or(file, |k| k.0),
                std::fs::read(path).unwrap_or_default(),
            ));
            self.read_sources();
        }
        // The replay maps accepted presentation records to the candidate's stamps.
        let retain = |op: &Op| match op {
            Acknowledge(_) | Refuse(_) => matches!(answer, Answer::Verdict(Verdict::Accepted)),
            _ => edited || !edit,
        };
        if let Some(op) = host.filter(retain) {
            self.journal_call(op);
        }
        Ok(answer)
    }

    /// Read the data source again, in the journal's order so that a replay asks the same.
    pub(super) fn reread(&mut self) {
        if self.engine.reread() {
            self.absorb(None);
            self.between.push((self.journal.len(), Between::Reread));
        }
    }

    /// Wake specific compiled app sources (or all when `names` is empty) after `EXACT_REFRESH`.
    pub(crate) fn refresh_compiled_sources(&mut self, names: &[String]) -> bool {
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if self.engine.refresh_sources(&refs) {
            self.absorb(None);
            true
        } else {
            false
        }
    }

    /// Applies one compiled stream lifecycle or sample update directly to the engine.
    pub(crate) fn apply_compiled_stream(
        &mut self,
        ticket: Ticket,
        action: crate::libraries::StreamAction,
    ) -> bool {
        let Some((cap, _)) = self.books.held.get(&ticket).cloned() else {
            return false;
        };
        let mut ended = false;
        let verdict = match action {
            crate::libraries::StreamAction::Opened { lossless } => {
                self.engine.open_compiled_stream(&cap, lossless)
            }
            crate::libraries::StreamAction::Value { sequence, bytes } => self
                .engine
                .publish_compiled_stream_value(&cap, sequence, &bytes),
            crate::libraries::StreamAction::Table { sequence, table } => self
                .engine
                .publish_compiled_stream_table(&cap, sequence, &table),
            crate::libraries::StreamAction::RawBytes { sequence, bytes } => self
                .engine
                .publish_compiled_stream_bytes(&cap, sequence, &bytes),
            crate::libraries::StreamAction::Ended => {
                ended = true;
                self.engine.finish_compiled_stream(&cap)
            }
            crate::libraries::StreamAction::Failed(failure) => {
                ended = true;
                self.engine.deliver(&cap, Reply::Called(Err(failure)))
            }
        };
        if ended {
            self.books.outstanding.remove(&ticket);
        }
        if verdict == Verdict::Accepted {
            self.absorb(None);
            true
        } else {
            ended
        }
    }

    /// Ask again who is signed in, as a host does after a sign-in or a sign-out.
    pub(super) fn reread_account(&mut self) {
        if self.engine.reread_account() {
            self.absorb(None);
            let at = self.journal.len();
            self.between.push((at, Between::RereadAccount));
        }
    }

    pub(super) fn journal_call(&mut self, op: Op) {
        self.journal_call_at(op, None);
    }

    fn journal_call_at(&mut self, op: Op, source: Option<(PathBuf, SourceEdit)>) {
        let edit = matches!(
            op,
            Op::SetStyle { .. } | Op::Sync(Question::SetToken { .. })
        )
        .then(|| {
            self.edit_serial += 1;
            format!("engine-{}", self.edit_serial)
        });
        self.between
            .push((self.journal.len(), Between::Call { op, edit, source }));
    }

    fn last_edit(&self) -> String {
        self.between
            .last()
            .and_then(|(_, call)| call.edit())
            .expect("an accepted edit has a journal entry")
            .into()
    }

    fn edit_token(&mut self, name: String, value: String) -> Result<Answer, Refused> {
        match self.handle(Op::Sync(Question::SetToken { name, value }))? {
            Answer::Answered(Answered::Texts(diff)) => {
                let Answer::Design(design) = self.handle(Op::Design)? else {
                    unreachable!("the design read answers its revision")
                };
                Ok(Answer::TokenEdited {
                    diff,
                    design,
                    edit: self.last_edit(),
                })
            }
            answer => Ok(answer),
        }
    }

    fn authorize(&self, claimed: &CapabilityInfo) -> Result<&E::Capability, Verdict> {
        let same_holder = |expected: &CapabilityInfo| {
            claimed.session == expected.session
                && claimed.owner == expected.owner
                && claimed.kind == expected.kind
        };
        #[cfg(test)]
        use tests::AuthorizationStep;
        #[cfg(test)]
        self.count_authorization(AuthorizationStep::Held);
        let held = self.books.held.get(&claimed.ticket);
        if let Some((authority, seen)) = held.filter(|(_, seen)| same_holder(&seen.capability)) {
            #[cfg(test)]
            self.count_authorization(AuthorizationStep::Compare);
            if claimed.generation == seen.capability.generation {
                return Ok(authority);
            }
        }
        let archived_ticket = || {
            #[cfg(test)]
            self.count_authorization(AuthorizationStep::Archive);
            self.abandoned.has_ram_ticket(claimed.ticket)
        };
        #[cfg(test)]
        if self.generation_seed == Some(tests::GenerationSeed::LookupArchiveTwice) {
            std::hint::black_box(archived_ticket());
        }
        let abandoned = if archived_ticket() {
            #[cfg(test)]
            self.count_authorization(AuthorizationStep::ArchivedGeneration);
            self.abandoned.get_ram(claimed.ticket, claimed.generation)
        } else {
            None
        };
        if abandoned.is_some_and(|release| same_holder(&release.capability))
            || self.abandoned.is_evicted_holder(claimed)
        {
            return Err(Verdict::StaleGeneration);
        }
        let verdict = match held {
            None => Verdict::UnknownCapability,
            Some((_, seen)) if claimed.session != seen.capability.session => Verdict::WrongSession,
            Some((_, seen)) if claimed.owner != seen.capability.owner => Verdict::OwnerGone,
            Some((_, seen)) if claimed.kind != seen.capability.kind => Verdict::UnknownCapability,
            Some(_) => Verdict::StaleGeneration,
        };
        Err(verdict)
    }

    #[cfg(test)]
    fn count_authorization(&self, step: tests::AuthorizationStep) {
        let mut counts = self.authorization_counts.get();
        counts[step as usize] += 1;
        self.authorization_counts.set(counts);
    }

    fn offer_current(&mut self, legacy: &CapabilityInfo) {
        let ticket = legacy.ticket;
        if self.books.outstanding.contains(&ticket)
            && self.books.held.get(&ticket).is_some_and(|(_, work)| {
                work.capability.session == legacy.session
                    && work.capability.kind == legacy.kind
                    && work.method != CALL
            })
            && self.legacy_reoffered.insert(ticket)
        {
            self.legacy_offers.insert(ticket);
        }
    }

    fn take_work(&mut self) -> Vec<Seen> {
        let mut work = std::mem::take(&mut self.work);
        if !self.legacy_offers.is_empty() {
            let mut offers = std::mem::take(&mut self.legacy_offers);
            for queued in &work {
                offers.remove(&queued.capability.ticket);
            }
            work.extend(offers.into_iter().filter_map(|ticket| {
                self.books
                    .outstanding
                    .contains(&ticket)
                    .then(|| self.books.held[&ticket].1.clone())
            }));
        }
        work
    }

    fn absorb(&mut self, mut admitted: Option<(Ticket, Entry)>) {
        #[cfg(test)]
        let generation = self.restore_generation;
        #[cfg(not(test))]
        let generation = None;
        let work = self.test_work.as_mut().unwrap_or(&mut self.work);
        let cancelled = self.cancelled.len();
        let sinks = Some((work, &mut self.cancelled, &mut self.asked));
        self.books.take(&mut self.engine, generation, sinks);
        if self.cancelled.len() > cancelled {
            self.record_timeouts(cancelled);
            self.drop_cancelled_replies();
        }
        let turns = self.engine.turns(self.turns());
        let moved = !turns.is_empty();
        for turn in turns {
            // A refused edit can follow a committed focus transfer in the same turn.
            let detail = self.engine.read_engine().detail(turn.index);
            let unchanged = turn.verdict == Verdict::CommitRefused
                && turn.writes.is_empty()
                && turn.released.is_empty()
                && turn.cancelled.is_empty()
                && !detail.is_some_and(|d| d.focus_changed)
                && matches!(&turn.cause, Cause::Event(event) if !matches!(event, Event::Clock { .. }));
            let entry = match turn.cause {
                Cause::Open(url) => Entry::Open(url),
                Cause::Event(_) if detail.is_some_and(|d| d.secure_input) => Entry::SecureInput,
                Cause::Event(Event::Clock { .. })
                    if matches!(admitted, Some((_, Entry::StreamChange))) =>
                {
                    Entry::StreamChange
                }
                Cause::Event(event) => Entry::Event(event, turn.arrival),
                Cause::ClockFired(firing) => Entry::Clock(firing),
                Cause::Deliver(ticket) => admitted
                    .take_if(|(t, _)| *t == ticket)
                    .map_or(Entry::Deliver(ticket, None), |(_, entry)| entry),
                Cause::Edit(_) => Entry::Edit,
            };
            let (moved, at) = self.digests[self.journal.len()];
            self.digests.push(match unchanged {
                true => (moved, at),
                false => (moved + 1, entry.digest(at)),
            });
            self.journal.push(entry);
            self.revisions.push(self.seen);
            self.mounts.push(Default::default());
        }
        // The scene after the request: what changed is the last turn's.
        if let Some(last) = moved.then(|| self.mounts.last_mut()).flatten() {
            let before = std::mem::replace(&mut self.shown, Self::scene_of(&self.engine));
            *last = delta(&before, &self.shown);
        }
        if moved {
            self.save_window();
        }
    }
    /// The identity of every node of the engine's scene, sorted and deduplicated.
    fn scene_of(engine: &E) -> Vec<MountKey> {
        let mut out: Vec<_> = match engine.plain_mounts() {
            Some(p) => p
                .into_iter()
                .map(|(s, k)| MountKey::new(s, None, k))
                .collect(),
            None => engine
                .scene()
                .into_iter()
                .map(|m| MountKey::new(m.site, m.use_id, m.keys.unwrap_or_default()))
                .collect(),
        };
        out.sort_unstable();
        out.dedup();
        out
    }
    /// The calls released since the last take, for the carrier.
    pub fn take_asked(&mut self) -> Vec<Asked> {
        let asked = std::mem::take(&mut self.asked).into_iter();
        let asked = asked.filter(|t| self.books.outstanding.contains(t));
        let asked = asked.filter_map(|t| self.books.held.get(&t).map(|(_, s)| (t, s)));
        asked
            .filter_map(|(ticket, seen)| {
                let saved = self.saved_calls.remove(&ticket);
                if saved.is_none() && !self.dispatched_calls.insert(ticket) {
                    return None;
                }
                Some(Asked {
                    epoch: seen.capability.generation,
                    ticket,
                    issued: crate::carried::Issued {
                        capability: seen.capability.clone(),
                        target: seen.target.clone(),
                    },
                    source: seen.url.clone(),
                    args: seen.body.clone(),
                    saved,
                })
            })
            .collect()
    }
    /// Deliver what the partition's writer answered, and journal the turns it caused.
    pub fn collected(&mut self) {
        if let Some(held) = self.deferred.as_mut().filter(|d| d.burst) {
            held.collected = true;
            return;
        }
        self.engine.collected();
        self.absorb(None);
    }
    /// Every call released, by ticket, with how it settled, read from the journal.
    fn calls(&self) -> Vec<api::Called> {
        if !self.books.held.values().any(|(_, s)| s.method == CALL) {
            return vec![];
        }
        let turns = self.engine.turns(0);
        let called = self
            .books
            .held
            .iter()
            .filter(|(_, (_, s))| s.method == CALL)
            .map(|(t, (_, seen))| {
                let delivered = self.journal.iter().enumerate().find_map(|(i, e)| match e {
                    Entry::Deliver(d, Some(reply)) if d == t => Some((turns.get(i), reply)),
                    _ => None,
                });
                let refused = |turn: &exact_engine_api::Turn| {
                    let detail = self.engine.detail(turn.index).and_then(|d| d.refusal);
                    format!("refused: {}", detail.unwrap_or(turn.verdict.fix().into()))
                };
                let settled = match delivered {
                    _ if self.books.outstanding.contains(t) => "outstanding".into(),
                    None => "cancelled".into(),
                    Some((Some(turn), _)) if turn.verdict != Verdict::Accepted => refused(turn),
                    Some((_, Reply::Called(Err(CallFailure { message, .. })))) => {
                        format!("failed: {message}")
                    }
                    Some(_) => "answered".into(),
                };
                api::Called {
                    ticket: *t,
                    target: seen.target.clone(),
                    source: seen.url.clone(),
                    args: exact_engine_carrier::args_json(&seen.body),
                    settled,
                }
            });
        #[cfg(test)]
        if self.seed == Some(crate::calls_tests::Seed::SharesTicket) {
            let mut one = BTreeMap::new();
            for c in called {
                one.entry((c.source.clone(), c.args.clone())).or_insert(c);
            }
            return one.into_values().collect();
        }
        called.collect()
    }
    /// Replace the engine with a fresh one replayed to checkpoint `id`.
    fn reopen(&mut self, id: &str) -> Result<Answer, Refused> {
        let (n, cursor, selected) = self.located(id)?;
        let result = self.restored(n, cursor, Some(id))?;
        self.selection.truncate(selected);
        Ok(result)
    }
    /// [`State::rebuild`] from the app's files as they stood at turn `n` and between-turn
    /// call `cursor`: the design as opened, which the replay's token edits write again, and
    /// the source as opened with the typed edits before `cursor` applied, which the replay
    /// skips. Each file is written back as it was when the replay is refused.
    fn restored(
        &mut self,
        n: usize,
        cursor: usize,
        restore: Option<&str>,
    ) -> Result<Answer, Refused> {
        let designs = |op: &Op| {
            matches!(
                op,
                Op::Sync(_)
                    | Op::Studio {
                        op: exact_studio::api::Op::Edit { .. },
                        ..
                    }
            )
        };
        let mut calls = self.between.iter().filter_map(|(_, r)| r.call());
        let designed = calls.any(designs);
        let typed: BTreeSet<_> = (self.between.iter())
            .filter_map(|(_, record)| Some(record.source()?.0.clone()))
            .collect();
        if !designed && typed.is_empty() {
            return self.rebuild_with_session(n, cursor, restore, None, None);
        }
        let not = |message: String| Refused::new(Code::NotReproduced, message);
        let outside = "the session's edits changed its app, and a session outside the app's `.exact` directory keeps no copy of it";
        let design = designed.then(|| {
            let kept = self.kept.clone();
            let kept =
                kept.map(|(opened, written)| TrackedFile::UnchangedOutside { opened, written });
            (false, self.design.clone(), kept)
        });
        let typed = typed.into_iter().map(|path| {
            let kept = self.typed.get(&path).cloned();
            (true, Some(path), kept)
        });
        // Each file an edit wrote: as opened, as last written, and as the replay starts.
        let mut files = vec![];
        for (typed, path, kept) in design.into_iter().chain(typed) {
            let Some(path) = path else {
                return Err(not(outside.into()));
            };
            let changed = || {
                let display = path.display();
                not(format!(
                    "{display} changed outside the session since its last edit"
                ))
            };
            let (opened, written) = match kept {
                None => return Err(not(outside.into())),
                Some(TrackedFile::ExternallyChanged) => return Err(changed()),
                Some(TrackedFile::UnchangedOutside { opened, written }) => (opened, written),
            };
            if std::fs::read(&path).ok().as_ref() != Some(&written) {
                return Err(changed());
            }
            let at = if typed {
                self.source_at(&path, &opened, cursor).map_err(not)?
            } else {
                opened.clone()
            };
            files.push((typed, path, opened, written, at));
        }
        let write =
            |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| not(e.to_string()));
        for (_, path, _, _, at) in &files {
            write(path, at)?;
        }
        let rebuilt = self.rebuild_with_session(n, cursor, restore, None, None);
        for (typed, path, opened, written, _) in files {
            if rebuilt.is_err() {
                write(&path, &written)?;
                continue;
            }
            let now = std::fs::read(&path).unwrap_or_default();
            if typed {
                let written = now;
                self.typed
                    .insert(path, TrackedFile::UnchangedOutside { opened, written });
            } else {
                self.kept = Some((opened, now));
            }
        }
        rebuilt
    }
    pub(super) fn check_saved_design(&self) -> Result<(), String> {
        if let Some((path, (_, written))) = self.design.as_ref().zip(self.kept.as_ref()) {
            if std::fs::read(path).ok().as_ref() != Some(written) {
                return Err(format!(
                    "{} changed outside the session; reopen it before editing",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    fn located(&self, id: &str) -> Result<(usize, usize, usize), Refused> {
        self.located_selection(id).ok_or_else(|| {
            Refused::new(
                Code::UnknownCheckpoint,
                format!("no checkpoint {id} on this session's journal"),
            )
        })
    }
    fn located_selection(&self, id: &str) -> Option<(usize, usize, usize)> {
        let (count, target) = api::parse_checkpoint(id)?;
        if api::checkpoint(count, target) != id {
            return None;
        }
        // Only board operations and selections add to the moved turn count.
        // Refusals can share that count, so keep every matching prefix.
        let n_all = self.journal.len();
        let boards = self.checkpoint_parts(n_all, self.between.len()).0 - self.digests[n_all].0;
        let extra = boards + self.selection.len() as u64;
        let first = self
            .digests
            .partition_point(|&(moved, _)| moved < count.saturating_sub(extra));
        let end = self.digests.partition_point(|&(moved, _)| moved <= count);
        (first..end).find_map(|n| {
            // Presentation resets preserve the checkpoint id. Include the latest
            // matching reset so replay can reproduce turns before the next take.
            let last = self.between.partition_point(|(at, _)| *at <= n);
            let (mut moved, mut digest) = self.digests[n];
            let mut found = None;
            for cursor in 0..=last {
                if cursor > 0 {
                    step_between(&mut moved, &mut digest, &self.between[cursor - 1]);
                }
                let Some(selected) = count.checked_sub(moved) else {
                    break;
                };
                let Ok(selected) = usize::try_from(selected) else {
                    continue;
                };
                if self.selection.includes((n, cursor), selected)
                    && self.selection.digest(digest, selected) == target
                {
                    found = Some((n, cursor, selected));
                }
            }
            found
        })
    }
    pub(super) fn check_state_schema(
        &mut self,
        read: &exact_session_host::StateRead,
    ) -> Result<(), String> {
        let schema = match &self.state_schema {
            Some(s) => s,
            None => self.state_schema.insert(self.engine.state_schema()?),
        };
        read.check_schema(schema)
    }

    fn read_state(&mut self, read: &exact_session_host::StateRead) -> Result<Vec<String>, String> {
        self.check_state_schema(read)?;
        self.engine.state(&read.paths)
    }

    /// Whether a wait's condition holds: what satisfied it, or the last value seen.
    pub fn holds(&mut self, until: &Until) -> Result<String, String> {
        let seen = match until {
            Until::TestData if self.waiting_for_calls() => {
                return Err("app calls outstanding".into())
            }
            Until::TestData if self.engine.collection_waits() => {
                return Err("collection work outstanding".into())
            }
            Until::TestData => return Ok("app calls settled".into()),
            Until::TestState { path, expected } => return self.test_state_holds(path, expected),
            Until::State { read, .. } => {
                return crate::condition::evaluate(until, self.read_state(read));
            }
            Until::Presented(wanted) => {
                if self.seen.presented == self.seen.engine {
                    while let Some(revision) = self
                        .engine
                        .take_revision()
                        .map_err(|e| format!("presentation: {e}"))?
                    {
                        let h = revision.header;
                        let ack = exact_engine_api::Acknowledgement::new(
                            h.session,
                            h.revision,
                            h.generation,
                        );
                        self.seen.engine = h.revision;
                        self.journal_call(Op::TakeRevision);
                        if self.engine.acknowledge(ack) != Verdict::Accepted {
                            return Err("presentation acknowledgement refused".into());
                        }
                        self.seen.presented = h.revision;
                        self.journal_call(Op::Acknowledge(ack));
                    }
                }
                return crate::condition::presented(
                    self.seen.engine,
                    self.seen.engine,
                    self.seen.presented,
                    wanted.unwrap_or(self.seen.engine),
                    true,
                );
            }
            Until::Settled(ticket) => {
                return match (
                    self.books.outstanding.contains(ticket),
                    self.books.held.contains_key(ticket),
                ) {
                    (false, true) => Ok(format!("request {ticket} settled")),
                    (true, _) => Err(format!("request {ticket} outstanding")),
                    (false, false) => Err(format!("no request {ticket} was released")),
                };
            }
            Until::Shows { test_id, .. } => {
                match self.engine.sync(Question::Find {
                    test_id: test_id.clone(),
                }) {
                    Ok(Answered::Node(Some(node))) => self.engine.sync(Question::Text { node }),
                    Ok(_) => Err(Verdict::AppRefused),
                    Err(verdict) => Err(verdict),
                }
            }
        };
        // A question drains posted input, so it may have run turns.
        self.absorb(None);
        let Until::Shows { test_id, text } = until else {
            unreachable!()
        };
        match seen {
            Ok(Answered::Texts(texts)) if texts.contains(text) => Ok(format!("{texts:?}")),
            Ok(Answered::Texts(texts)) => Err(format!("{texts:?}")),
            _ => Err(format!("no node has test id {test_id}")),
        }
    }
}

#[path = "record.rs"]
mod record;

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
