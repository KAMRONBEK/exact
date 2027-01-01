use crate::*;
use alloc::{string::String, vec, vec::Vec};

/// A clock this far before the `send` no longer says how much time has passed.
const CLOCK: i64 = 60_000;
const SLOWEST: i64 = 30_000;
/// A second tap on a cancel button must not abandon a request that a server may have.
const PAUSE: i64 = 10_000;

const OFFLINE: (&str, &str) = ("offline", "The request was not sent.");
const STORAGE: (&str, &str) = ("storage", "This device could not save the request.");
const CLOSED: (&str, &str) = ("closed", "The server did not do this and will not.");

#[derive(Clone, Debug)]
struct Entry {
    r: Record,
    /// What a launch may read: the last change that succeeded, and each that failed since.
    disk: Vec<Option<Record>>,
    /// What storage was asked to hold instead.
    flight: Option<Option<Record>>,
    /// The app forgot it, or has a newer one.
    gone: bool,
    /// The app forgot it before its turn with the end was over.
    leaving: bool,
    /// Its failure needs no record while its owner is present.
    bare: bool,
    /// The record is being marked before the first attempt.
    marking: bool,
    /// The call under way. True when a server may have an earlier attempt.
    call: Option<(Call, bool)>,
    /// Storage answered a save of how it ended.
    tried: bool,
    told: bool,
    shown: State,
    /// The latest time seen. A deadline that has passed stays passed.
    high: i64,
    /// Since when its person can see it in this phase.
    entered: i64,
    due: i64,
    calls: u32,
    retry: i64,
    failures: u32,
}

impl Entry {
    fn new(r: Record, disk: Option<Record>, now: i64) -> Self {
        let mut e = Self {
            shown: if disk.is_some() {
                State::Checking
            } else {
                State::Sending
            },
            high: r.since,
            entered: now,
            r,
            disk: vec![disk],
            flight: None,
            gone: false,
            leaving: false,
            bare: false,
            marking: false,
            call: None,
            tried: false,
            told: false,
            due: now,
            calls: 0,
            retry: now,
            failures: 0,
        };
        e.clock(now);
        e
    }
    fn clock(&mut self, now: i64) {
        self.high = self.high.max(now);
        if now < self.r.since - CLOCK {
            self.high = self.high.max(self.r.send_until);
        }
        // The clock may have gone back.
        self.due = self.due.min(now + SLOWEST);
        self.retry = self.retry.min(now + SLOWEST);
        self.entered = self.entered.min(now);
    }
    fn show(&mut self) {
        let first = !self.on_disk() || self.marking || self.call == Some((Call::Request, false));
        self.shown = match self.r.phase {
            Phase::Send if first => State::Sending,
            Phase::Send if self.r.may_have => State::Checking,
            Phase::Send => State::Waiting,
            Phase::Closing => State::Closing,
            // The app reads an end only when it is told.
            _ if !self.told && !self.r.seen => return,
            Phase::Lost => State::Lost,
            Phase::Done => State::Done,
            Phase::Failed => State::Failed,
        };
    }
    fn enter(&mut self, phase: Phase, now: i64) {
        self.r.phase = phase;
        self.tried = false;
        self.entered = now;
        self.due = now;
        self.calls = 0;
        self.retry = now;
    }
    /// A refusal by the server says more than `why`.
    fn fail(&mut self, why: &(&str, &str), now: i64) {
        self.r.refusal.get_or_insert_with(|| failure(why));
        self.enter(Phase::Failed, now);
    }
    /// The request is never sent again. A server may have it.
    fn stop(&mut self, now: i64) {
        let phase = if self.r.closing.is_some() {
            Phase::Closing
        } else {
            Phase::Lost
        };
        self.enter(phase, now);
    }
    fn unmark(&mut self) {
        if core::mem::take(&mut self.marking) {
            self.r.may_have = false;
            self.r.attempts -= 1;
        }
    }
    fn expired(&self) -> bool {
        self.high >= self.r.send_until
    }
    fn on_disk(&self) -> bool {
        self.disk.iter().all(Option::is_some)
    }
    /// A launch would know that a server may have the request.
    fn marked(&self) -> bool {
        self.disk
            .iter()
            .all(|r| r.as_ref().is_some_and(|r| r.may_have))
    }
    /// What a launch may read, now or when storage has done its work.
    fn on_disk_soon(&self) -> impl Iterator<Item = Phase> + '_ {
        let records = self.disk.iter().chain(&self.flight).flatten();
        records.map(|r| r.phase)
    }
    /// It has not ended, or a launch could go on with it.
    fn open(&self) -> bool {
        !self.gone && self.r.phase.open() || self.on_disk_soon().any(Phase::open)
    }
    fn absent(&self) -> bool {
        self.disk == [None]
    }
    /// Storage has nothing of it and works on nothing.
    fn clean(&self) -> bool {
        self.flight.is_none() && self.absent()
    }
    /// Its first save is under way.
    fn first_save(&self) -> bool {
        self.flight.is_some() && self.absent()
    }
    /// What storage should hold instead, if that differs. `held`: an earlier one goes first.
    fn change(&self, own: bool, held: bool) -> Option<Option<&Record>> {
        let bare = self.gone || self.bare && own;
        let want = (!bare).then_some(&self.r);
        let waits = self.flight.is_some() || held && want.is_some() && self.absent();
        let same = matches!(&self.disk[..], [one] if one.as_ref() == want);
        (!waits && !same).then_some(want)
    }
    fn stored(&mut self, succeeded: bool, own: bool, now: i64, random: f64) {
        let Some(asked) = self.flight.take() else {
            return;
        };
        self.tried |= asked.as_ref().is_some_and(|r| r.phase == self.r.phase);
        if succeeded {
            self.bare &= asked.is_none();
            self.disk = vec![asked];
            self.failures = 0;
            self.retry = now;
            return;
        }
        self.failures = self.failures.saturating_add(1);
        self.retry = now + delay(self.failures, random);
        match &asked {
            Some(_) if self.r.phase == Phase::Send && self.absent() => {
                self.fail(&STORAGE, now);
                self.bare = true;
            }
            // A removal needs no space.
            Some(r) if r.phase == Phase::Failed && own => {
                self.bare = true;
                self.retry = now;
            }
            None => self.bare = false,
            _ => {}
        }
        if !self.disk.contains(&asked) {
            self.disk.push(asked);
        }
    }
    fn ended(&mut self, end: End, now: i64, random: f64) {
        let Some((call, earlier)) = self.call.take() else {
            return;
        };
        match (call, end) {
            (_, End::Answer(text)) => {
                self.r.answer = Some(text);
                return self.enter(Phase::Done, now);
            }
            (Call::Request, End::Unsent) if !earlier => {
                self.r.may_have = false;
                if self.r.phase != Phase::Send {
                    return self.fail(&CLOSED, now);
                }
            }
            (Call::Request, End::Refused(refusal)) => {
                self.r.refusal = Some(refusal);
                if !earlier {
                    self.r.may_have = false;
                    return self.enter(Phase::Failed, now);
                }
                if self.r.phase == Phase::Send {
                    return self.stop(now);
                }
            }
            (Call::Closing, End::None) => return self.fail(&CLOSED, now),
            _ => {}
        }
        if (call == Call::Request) == (self.r.phase == Phase::Send) {
            self.calls = self.calls.saturating_add(1);
            self.due = now + delay(self.calls, random);
        }
    }
    fn begin(&mut self, call: Call, earlier: bool, out: &mut Vec<Effect>) {
        self.call = Some((call, earlier));
        out.push(Effect::Start {
            id: self.r.id.clone(),
            call,
            request: match call {
                Call::Request => self.r.request.clone(),
                Call::Closing => self.r.closing.clone().unwrap_or_default(),
            },
        });
    }
    fn tell(&mut self, out: &mut Vec<Effect>) {
        if self.told || self.r.seen {
            return;
        }
        let ended = |r: &Option<Record>| r.as_ref().is_some_and(|r| r.phase == self.r.phase);
        let kept = self.tried || self.disk.iter().all(ended);
        let outcome = match self.r.phase {
            Phase::Done if kept => Outcome::Done(self.r.answer.clone().unwrap_or_default()),
            // The answer may still come.
            Phase::Lost if kept && self.call.is_none() => Outcome::Lost,
            // While a launch could send it again, the person must not ask again.
            Phase::Failed if self.on_disk_soon().all(|p| p == Phase::Failed) => {
                Outcome::Failed(self.r.refusal.clone().unwrap_or_else(|| failure(&CLOSED)))
            }
            _ => return,
        };
        self.told = true;
        let id = self.r.id.clone();
        out.push(Effect::Tell { id, outcome });
    }
    fn drive(&mut self, own: bool, others: Others, now: i64, out: &mut Vec<Effect>) {
        let Others {
            blocked,
            held,
            replaced,
        } = others;
        if self.marking && self.flight.is_none() {
            if self.marked() && own && !blocked && !self.gone && !self.expired() {
                self.marking = false;
                self.begin(Call::Request, false, out);
            } else {
                self.unmark();
            }
        }
        if self.call.is_none() && !self.marking {
            if self.r.phase == Phase::Send && self.expired() && !self.first_save() {
                if self.r.may_have {
                    self.stop(now);
                } else {
                    self.fail(&OFFLINE, now);
                }
            }
            if self.r.phase == Phase::Closing && self.high >= self.r.close_until {
                self.enter(Phase::Lost, now);
            }
        }
        self.gone |= self.r.seen && (replaced || self.r.phase == Phase::Failed);
        if self.gone && self.call.take().is_some() {
            out.push(Effect::Cancel(self.r.id.clone()));
        }
        if own && !self.gone {
            self.tell(out);
            if self.call.is_none() && now >= self.due {
                match self.r.phase {
                    Phase::Closing => self.begin(Call::Closing, true, out),
                    Phase::Send if blocked || !self.on_disk() || self.marking => {}
                    Phase::Send if self.r.may_have => {
                        self.r.attempts = self.r.attempts.saturating_add(1);
                        self.begin(Call::Request, true, out);
                    }
                    Phase::Send if self.flight.is_none() && now >= self.retry => {
                        self.r.attempts += 1;
                        self.r.may_have = true;
                        self.marking = !self.marked();
                        if !self.marking {
                            self.begin(Call::Request, false, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        let change = self.change(own, held).filter(|_| now >= self.retry);
        if let Some(want) = change.map(|want| want.cloned()) {
            out.push(match &want {
                Some(r) => Effect::Save(r.clone()),
                None => Effect::Remove(self.r.id.clone()),
            });
            self.flight = Some(want);
        }
        self.show();
    }
    fn wake(&self, own: bool, others: Others) -> Option<i64> {
        let storage = self.change(own, others.held).is_some();
        let busy = self.call.is_some() || self.marking || self.first_save();
        let waits = !busy && !self.gone && self.r.phase.open();
        let sends = self.r.phase == Phase::Send;
        let until = if sends {
            self.r.send_until
        } else {
            self.r.close_until
        };
        // The first attempt waits for storage too, which wakes the machine by itself.
        let marks = sends && !self.r.may_have;
        let idle = !marks || self.flight.is_none();
        let calls = waits && own && idle && !(sends && (others.blocked || !self.on_disk()));
        let due = if marks {
            self.due.max(self.retry)
        } else {
            self.due
        };
        [
            storage.then_some(self.retry),
            waits.then_some(until),
            calls.then_some(due),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

/// What the other operations of the same mutation and owner mean for one.
#[derive(Clone, Copy)]
struct Others {
    /// Another one goes first.
    blocked: bool,
    /// Storage still has an earlier one that is being removed. After a launch, both would be sent.
    held: bool,
    /// A later one is on disk.
    replaced: bool,
}

/// Decides what to save, send and tell for one mutation and owner.
#[derive(Clone, Debug, Default)]
pub struct Machine {
    entries: Vec<Entry>,
    owner: String,
    now: i64,
    wake: Option<i64>,
}

impl Machine {
    /// No operation, record or storage work remains.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// The operations of the current owner, in the order of their sends.
    pub fn operations(&self) -> impl Iterator<Item = (&Record, State)> {
        self.entries
            .iter()
            .filter(|e| !e.gone && !e.leaving && e.r.owner == self.owner)
            .map(|e| (&e.r, e.shown))
    }
    /// Takes what happened, with a random number from 0 to 1. Gives what to do, in order.
    pub fn step(&mut self, input: Input, random: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        let now = match &input {
            Input::Launch { now, .. }
            | Input::Send { now, .. }
            | Input::Stored { now, .. }
            | Input::Ended { now, .. }
            | Input::Time(now)
            | Input::Forget { now, .. }
            | Input::Owner { now, .. }
            | Input::Told { now, .. } => *now,
        };
        self.clock(now);
        let woken = matches!(input, Input::Time(_));
        match input {
            Input::Launch { records, owner, .. } => {
                *self = Self {
                    owner,
                    now,
                    ..Self::default()
                };
                for (key, text) in records {
                    match decode(&text) {
                        Some(r) if r.id == key => {
                            self.entries.push(Entry::new(r.clone(), Some(r), now));
                        }
                        _ => out.push(Effect::Unreadable(key)),
                    }
                }
            }
            Input::Send { record, queue, .. } => self.send(record, queue, &mut out),
            Input::Stored { id, succeeded, .. } => {
                let owner = self.owner.clone();
                if let Some(e) = self.entry(&id) {
                    let own = e.r.owner == owner;
                    e.stored(succeeded, own, now, random);
                }
            }
            Input::Ended { id, end, .. } => {
                if let Some(e) = self.entry(&id) {
                    e.ended(end, now, random);
                }
            }
            Input::Time(_) => {}
            Input::Forget { mutation, .. } => {
                let owner = self.owner.clone();
                let mine = |e: &&mut Entry| e.r.mutation == mutation && e.r.owner == owner;
                for e in self.entries.iter_mut().filter(mine) {
                    match e.r.phase {
                        Phase::Send => {
                            e.unmark();
                            if e.r.may_have {
                                e.stop(now);
                            } else {
                                e.gone = true;
                            }
                        }
                        Phase::Closing => e.gone |= now >= e.entered + PAUSE,
                        // An end that the app does not know yet is told first.
                        _ => {
                            e.gone |= e.r.seen;
                            e.leaving |= e.told;
                        }
                    }
                }
            }
            Input::Owner { owner, .. } => {
                if owner != self.owner {
                    // Its person sees each of them anew.
                    for e in self.entries.iter_mut().filter(|e| !e.r.seen) {
                        e.told = false;
                        e.leaving = false;
                        e.entered = now;
                    }
                }
                self.owner = owner;
            }
            Input::Told { id, .. } => {
                if let Some(e) = self.entry(&id) {
                    e.r.seen |= e.told;
                    e.gone |= e.r.seen && e.leaving;
                }
            }
        }
        self.drive(woken, &mut out);
        out
    }
    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.r.id == id)
    }
    fn clock(&mut self, now: i64) {
        self.now = now;
        for e in &mut self.entries {
            e.clock(now);
        }
    }
    fn send(&mut self, mut r: Record, queue: bool, out: &mut Vec<Effect>) {
        let open = |e: &Entry| same(&e.r, &r) && !e.gone && !e.told && !e.r.seen;
        if r.owner != self.owner
            || self.entries.iter().any(|e| e.r.id == r.id)
            || !queue && self.entries.iter().any(open)
        {
            return;
        }
        if r.request.len() + r.closing.as_ref().map_or(0, String::len) > LIMIT {
            let outcome = Outcome::Failed(failure(&STORAGE));
            out.push(Effect::Tell { id: r.id, outcome });
            return;
        }
        let last = self.entries.iter().map(|e| e.r.place).max().unwrap_or(0);
        r.place = last.saturating_add(1);
        self.entries.push(Entry::new(r, None, self.now));
    }
    fn drive(&mut self, woken: bool, out: &mut Vec<Effect>) {
        self.entries.sort_by_key(|e| e.r.place);
        let mut wake: Option<i64> = None;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            let others = || {
                let alike = |(j, o): &(usize, &Entry)| *j != i && same(&o.r, &e.r);
                self.entries.iter().enumerate().filter(alike)
            };
            let held = others().any(|(j, o)| j < i && o.gone && !o.clean());
            let relation = Others {
                held,
                blocked: others().any(|(j, o)| {
                    j < i && o.r.phase != Phase::Done && o.open()
                        || o.marking
                        || matches!(o.call, Some((Call::Request, _)))
                }),
                replaced: others().any(|(j, o)| j > i && !o.gone && o.on_disk()),
            };
            let own = e.r.owner == self.owner;
            let e = &mut self.entries[i];
            e.drive(own, relation, self.now, out);
            if let Some(at) = e.wake(own, relation) {
                wake = Some(wake.map_or(at, |old| old.min(at)));
            }
        }
        self.entries.retain(|e| !e.gone || !e.clean());
        // A timer that fired early is armed again.
        if let Some(at) = wake.filter(|_| woken || self.wake != wake) {
            out.push(Effect::Wake(at));
        }
        self.wake = wake;
    }
}

fn same(a: &Record, b: &Record) -> bool {
    a.mutation == b.mutation && a.owner == b.owner
}
fn failure((code, message): &(&str, &str)) -> Failure {
    Failure {
        code: (*code).into(),
        message: (*message).into(),
        reason: String::new(),
    }
}
/// 1 s, doubling to 30 s, of which half is random.
fn delay(tries: u32, random: f64) -> i64 {
    let longest = (1000i64 << tries.saturating_sub(1).min(5)).min(SLOWEST);
    let random = if random >= 0.0 { random.min(1.0) } else { 0.0 };
    longest / 2 + (longest as f64 / 2.0 * random) as i64
}
