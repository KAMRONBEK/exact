use super::engine::{Plans, Window as NativeWindow, EPOCH};
use super::server::{Model, Request, Server};
use super::*;
use exact_core_engine::Capability;
use exact_engine_api::{Engine, FailureKind, Reply, Work};
use exact_kept_store::Memory;
use exact_plan::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Report {
    pub fault: Option<String>,
    pub trace: Vec<String>,
}

#[derive(Default)]
pub(super) struct Audit {
    pub trace: Vec<String>,
    pub fault: Option<String>,
    pub answers: BTreeSet<String>,
    pub failures: Vec<Request>,
    sent: BTreeMap<String, Request>,
    admitted: BTreeSet<String>,
    cleared: BTreeSet<String>,
    replaced: BTreeSet<String>,
    ended: BTreeSet<String>,
    discharged: BTreeSet<String>,
    turns: u64,
    working: Option<Request>,
    conflict: bool,
    owner: String,
    target: String,
}
impl Audit {
    fn fail(&mut self, statement: u8, why: impl std::fmt::Display) {
        self.fault.get_or_insert_with(|| format!("statement {statement}: {why}"));
    }
    pub fn inspect<S: Server>(&mut self, window: &NativeWindow, index: usize, server: &S) {
        let records = window.records();
        self.events(window, server);
        if let Some((owner, answer, failure, operation)) = window.read(index) {
            if owner != self.owner
                && (answer != Value::NONE || failure != Value::NONE || operation != Value::NONE)
            {
                self.fail(3, "another owner sees the operation or outcome");
            }
        }
        for request in self.sent.values().cloned().collect::<Vec<_>>() {
            if !records.iter().any(|r| r.id == request.id)
                && !self.cleared.contains(&request.id)
                && !self.discharged.contains(&request.id)
                && !(self.ended.contains(&request.id) && self.replaced.contains(&request.id))
            {
                self.fail(
                    2,
                    format!("record {} disappears before the app clears its outcome", request.id),
                );
            }
        }
        for turn in window.core.turns(self.turns) {
            self.turns = turn.index + 1;
            self.trace.push(format!(
                "turn {} {:?} {:?} writes={:?} released={:?}",
                turn.index, turn.cause, turn.verdict, turn.writes, turn.released
            ));
        }
        self.trace.push(format!("disk={records:?}"));
        self.check_server(server, window.now());
    }
    fn events<S: Server>(&mut self, window: &NativeWindow, server: &S) {
        use exact_core_engine::KeptEvent;
        for event in window.events() {
            self.trace.push(format!("app {event:?}"));
            match event {
                KeptEvent::Outcome(record) if record.mutation == self.target => {
                    let request = Request {
                        id: record.id.clone(),
                        owner: record.owner.clone(),
                        since: record.since,
                    };
                    if record.phase == exact_kept::Phase::Failed
                        && server.excludes_work(&request, window.now())
                    {
                        self.discharged.insert(record.id.clone());
                    }
                    self.ended.insert(record.id);
                }
                KeptEvent::Send { id, mutation, cleared, .. } if mutation == self.target => {
                    self.admitted.insert(id);
                    self.replaced.extend(cleared);
                }
                KeptEvent::Clear { ids } => self.cleared.extend(ids),
                KeptEvent::Handler { id, mutation, owner, failure, record, .. }
                    if mutation == self.target =>
                {
                    if record.as_ref().is_some_and(|r| r.owner != owner) {
                        self.fail(3, "another owner runs the mutation's handler");
                    }
                    let request = Request {
                        id: id.clone(),
                        owner,
                        since: record.as_ref().map_or(window.now(), |r| r.since),
                    };
                    if let Some(code) = failure {
                        let unsent = !self.sent.contains_key(&id)
                            && (record.as_ref().is_some_and(|r| !r.may_have && !r.phase.open())
                                || code == "storage"
                                    && !window
                                        .records()
                                        .iter()
                                        .any(|r| r.id == id && r.phase.open()));
                        if !unsent && !server.excludes_work(&request, window.now()) {
                            self.fail(4, "on failed runs without proof that work cannot happen");
                        }
                        if !unsent {
                            self.failures.push(request);
                        }
                    } else if !self.answers.contains(&id)
                        || record
                            .as_ref()
                            .is_none_or(|r| r.answer.is_none() || r.owner != request.owner)
                    {
                        self.fail(4, "then runs without the server's answer");
                    }
                }
                _ => {}
            }
        }
    }
    pub fn send(
        &mut self,
        window: &NativeWindow,
        work: &Work<Capability>,
        index: usize,
    ) -> Option<(Request, bool)> {
        if self.target.is_empty() {
            self.target = work.target.clone();
        }
        let (request, closing) = match window.request(work) {
            Ok(request) => request,
            Err(why) => {
                self.fail(2, why);
                return None;
            }
        };
        if !self.admitted.contains(&request.id) {
            self.fail(1, "an attempt has no admitted app send");
        }
        if !window
            .release_records(work)
            .iter()
            .any(|r| r.id == request.id && (closing || r.may_have))
        {
            self.fail(2, "request leaves before its mark is saved");
        }
        if window.read(index).is_none_or(|r| r.0 != request.owner) {
            self.fail(3, "another owner sends the record");
        }
        self.sent.insert(request.id.clone(), request.clone());
        self.trace.push(format!(
            "send {:?} closing={closing} {} {} {:?} {:?}",
            request, work.method, work.url, work.headers, work.body
        ));
        Some((request, closing))
    }
    fn deliver(
        &mut self,
        window: &mut NativeWindow,
        work: &Work<Capability>,
        request: &Request,
        reply: Reply,
    ) {
        if matches!(&reply, Reply::Response { status: 200..=299, body, .. } if body != b"null" || window.request(work).is_ok_and(|(_, closing)| !closing))
        {
            self.answers.insert(request.id.clone());
        }
        let reply = window.packet(work, reply);
        self.trace.push(format!("deliver {} {reply:?}", request.id));
        window.deliver(work, reply);
    }
    pub fn check_server<S: Server>(&mut self, server: &S, now: i64) {
        let mut counts = BTreeMap::new();
        for (id, _) in server.work() {
            *counts.entry(id).or_insert(0) += 1;
        }
        if counts.values().any(|n| *n > 1) || counts.keys().any(|id| !self.admitted.contains(*id)) {
            self.fail(1, "the server does the work more than once for an ask");
        }
        for request in self.failures.clone() {
            if !server.excludes_work(&request, now) {
                self.fail(4, "work can happen after on failed");
            }
        }
    }
}

pub(super) fn run(
    plans: &Plans,
    index: usize,
    path: &[Input],
    cell: Cell,
    world: &mut World,
) -> Result<Report, String> {
    #[cfg(test)]
    let _seed = super::tests::scope(plans, cell);
    let plan = plans.original.plan();
    let row = &plan.kept_mutations[index];
    let mutation = &plan.mutations[row.mutation.0 as usize];
    let value = crate::results::sample(plan, mutation.ty, false, &mut 128)
        .ok_or("the generator cannot make this mutation's answer")?;
    let answer = Reply::Response {
        status: 200,
        headers: vec![],
        body: serde_json::to_vec(&value).map_err(|e| e.to_string())?,
    };
    let within = retention(row);
    #[cfg(test)]
    if let Some(mut server) = super::tests::server(plans.seed.get()) {
        return run_server(plans, index, path, cell, world, &mut server, false);
    }
    let mut report = Report { fault: None, trace: vec![] };
    for refuse in [false, true] {
        if refuse
            && !matches!(
                cell,
                Cell(Point::Worked, Interruption::Disconnect | Interruption::Relaunch)
            )
        {
            break;
        }
        let mut server = Model::new(answer.clone(), within);
        match run_server(plans, index, path, cell, world, &mut server, refuse) {
            Ok(next) => {
                report.fault = report.fault.or(next.fault);
                report.trace.extend(next.trace);
            }
            Err(why) if report.fault.is_some() => {
                report.trace.push(why);
                break;
            }
            Err(why) => return Err(why),
        }
    }
    Ok(report)
}

fn retention(row: &exact_plan::KeptMutationsRow) -> i64 {
    if row.within_ms > 0. {
        row.within_ms as i64
    } else {
        row.keep_ms as i64 + 60_000
    }
}

fn lost() -> Reply {
    Reply::Failed { kind: FailureKind::Network, message: "the reply is lost".into() }
}

pub(super) fn run_server<S: Server>(
    plans: &Plans,
    index: usize,
    path: &[Input],
    Cell(point, interruption): Cell,
    world: &mut World,
    server: &mut S,
    refuse: bool,
) -> Result<Report, String> {
    use Interruption::*;
    use Point::*;
    let plan = plans.original.plan();
    let row = &plan.kept_mutations[index];
    let target = plan.str(plan.mutations[row.mutation.0 as usize].name);
    let memory = Memory::new(17);
    let mut window = plans.window(false, memory.clone(), 701, EPOCH)?;
    let prefix = path
        .get(..path.len().checked_sub(1).ok_or("empty grid path")?)
        .ok_or("empty grid prefix")?;
    let settings = match &plans.prefix {
        Some(start) => Some(start.replay(&mut window, world)?.0),
        None => {
            window.replay(prefix, world)?;
            None
        }
    };
    let started_at = window.now();
    let mut audit = Audit {
        owner: window.read(index).ok_or("no kept projection")?.0,
        target: target.into(),
        trace: path.iter().map(ToString::to_string).collect(),
        ..Audit::default()
    };
    audit.trace.push(format!("cell {point:?} {interruption:?} refuse={refuse}"));
    let result = (|| -> Result<(), String> {
        if matches!(point, BeforeSave | AfterSave) {
            window.store.arm(point, target);
        }
        if !window.input(path.last().ok_or("no press")?)? {
            return Err("the sending press did not replay".into());
        }
        window.pump(world)?;
        audit.inspect(&window, index, server);
        let mut active = None;
        let mut request = None;
        let mut reply = None;
        if !matches!(point, BeforeSave | AfterSave) {
            let work = window.take(target).into_iter().next().ok_or_else(|| {
                format!("the first kept attempt did not replay; disk={:?}", window.records())
            })?;
            request = audit.send(&window, &work, index).map(|(request, _)| request);
            active = Some(work);
            if let Some(request) = &request {
                if matches!(point, Working | Worked | AnswerArrived | AnswerSaved) {
                    reply = server.request(request, window.now());
                }
                if point == Working {
                    audit.working = Some(request.clone());
                }
                if matches!(point, Worked | AnswerArrived | AnswerSaved) && reply.is_none() {
                    reply = Some(server.finish(request, window.now(), refuse));
                }
                if matches!(point, AnswerArrived | AnswerSaved) {
                    window.store.arm(point, target);
                    audit.deliver(
                        &mut window,
                        active.as_ref().unwrap(),
                        request,
                        reply.clone().ok_or("the model has no answer")?,
                    );
                    active = None;
                    window.pump(world)?;
                }
            }
        }
        audit.inspect(&window, index, server);
        let mut late = None;
        let mut sibling = None;
        match interruption {
            Disconnect | Late => {
                if let (Some(work), Some(request)) = (active.take(), request.clone()) {
                    audit.deliver(&mut window, &work, &request, lost());
                    if interruption == Late {
                        late = Some((request, point == Working));
                        if point != Working {
                            window.advance(started_at.saturating_add(row.keep_ms as i64 + 1));
                        }
                    } else {
                        if point == BytesLeft {
                            let _ = server.request(&request, window.now());
                            let _ = server.finish(&request, window.now(), false);
                        }
                    }
                }
            }
            Relaunch | Rollback => {
                if point == BytesLeft {
                    late = request.clone().map(|request| (request, false));
                }
                let now = window.now();
                window.store.abort();
                drop(window);
                if interruption == Rollback {
                    let mut changed = plans.window(true, memory.clone(), 702, now)?;
                    if let Some(start) = &plans.prefix {
                        start.reopen(&mut changed, world, settings.clone().unwrap())?;
                    } else {
                        changed.replay_present(prefix, world)?;
                    }
                    process(&mut changed, index, target, server, world, &mut audit, false)?;
                    changed.store.abort();
                    drop(changed);
                }
                window = plans.window(false, memory.clone(), 703, now)?;
                if let Some(start) = &plans.prefix {
                    start.reopen(&mut window, world, settings.clone().unwrap())?;
                } else {
                    window.replay_present(prefix, world)?;
                }
                audit.turns = 0;
                active = None;
            }
            Owner => {
                window.owner(index, Some(format!("{}-grid-other-owner", audit.owner)));
                window.store.resume(false);
                window.pump(world)?;
                audit.events(&window, server);
                for work in window.take(target) {
                    if let Some((request, _)) = audit.send(&window, &work, index) {
                        audit.deliver(&mut window, &work, &request, lost());
                    }
                }
                audit.inspect(&window, index, server);
                if let (Some(work), Some(request)) = (active.take(), request.as_ref()) {
                    let reply = reply.clone().unwrap_or_else(|| {
                        if point == Working {
                            lost()
                        } else {
                            server
                                .request(request, window.now())
                                .unwrap_or_else(|| server.finish(request, window.now(), false))
                        }
                    });
                    audit.deliver(&mut window, &work, request, reply);
                    window.pump(world)?;
                    audit.inspect(&window, index, server);
                }
                window.owner(index, None);
            }
            Window => {
                let mut second = window.sibling(&plans.original, 704)?;
                #[cfg(test)]
                super::tests::second(&window, &mut second, active.as_ref());
                // A shared pending operation can disable or replace a prefix's control.
                if let Some(start) = &plans.prefix {
                    start.reopen(&mut second, world, settings.clone().unwrap())?;
                } else {
                    second.replay_present(prefix, world)?;
                }
                second.input(path.last().unwrap())?;
                second.pump(world)?;
                sibling = Some(second);
                window.store.resume(false);
            }
            SaveFails => {
                if window.store.paused() {
                    window.store.resume(true);
                } else {
                    window.store.fail_next(target);
                }
            }
        }
        if window.store.paused() {
            window.store.resume(false);
        }
        if let (Some(work), Some(request)) = (active.take(), request.as_ref()) {
            let answer = reply.unwrap_or_else(|| {
                if point == Working {
                    lost()
                } else {
                    server
                        .request(request, window.now())
                        .unwrap_or_else(|| server.finish(request, window.now(), false))
                }
            });
            audit.deliver(&mut window, &work, request, answer);
        }
        for round in 0..128 {
            window.pump(world)?;
            process(&mut window, index, target, server, world, &mut audit, false)?;
            if let Some(second) = &mut sibling {
                second.pump(world)?;
                process(second, index, target, server, world, &mut audit, false)?;
            }
            window.pump(world)?;
            audit.inspect(&window, index, server);
            let open = window.records().iter().any(|r| r.mutation == target && r.phase.open());
            if !open && !window.waits() {
                break;
            }
            if round == 127 {
                return Err(
                    "the interrupted operation does not become quiescent in 128 rounds".into()
                );
            }
            if window.waits() || sibling.as_ref().is_some_and(|w| w.waits()) {
                continue;
            }
            if window.has_work(target) || sibling.as_ref().is_some_and(|w| w.has_work(target)) {
                continue;
            }
            let Some(next) =
                window.next().into_iter().chain(sibling.as_ref().and_then(|w| w.next())).min()
            else {
                return Err("an open operation has no deadline".into());
            };
            window.advance(next);
            if let Some(second) = &mut sibling {
                second.advance(next);
            }
        }
        if let Some(request) = &request {
            audit.trace.push(format!("network repeats {} after the outcome", request.id));
            if server.request(request, window.now()).is_none() {
                let _ = server.finish(request, window.now(), false);
            }
        }
        let mut settled_at = window.now();
        if let Some((request, _)) = late {
            settled_at = settled_at.max(started_at.saturating_add(row.keep_ms as i64 + 1));
            audit.trace.push(format!("late request {}", request.id));
            if server.request(&request, settled_at).is_none() {
                let _ = server.finish(&request, settled_at, false);
            }
            settled_at =
                settled_at.max(request.since.saturating_add(retention(row)).saturating_add(2));
            server.expire(settled_at);
            if server.request(&request, settled_at).is_none() {
                let _ = server.finish(&request, settled_at, false);
            }
        }
        audit.check_server(server, settled_at);
        audit.trace.push(format!("server work={:?}", server.work()));
        if point == Working && !audit.conflict {
            return Err("the Working cell observes no retry answered 409".into());
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(Report { fault: audit.fault, trace: audit.trace }),
        Err(why) => stopped(audit, &why),
    }
}

fn process<S: Server>(
    window: &mut NativeWindow,
    index: usize,
    target: &str,
    server: &mut S,
    world: &mut World,
    audit: &mut Audit,
    refuse: bool,
) -> Result<(), String> {
    audit.events(window, server);
    for work in window.take(target) {
        let Some((request, closing)) = audit.send(window, &work, index) else {
            continue;
        };
        let reply = if closing {
            server.close(&request, window.now())
        } else {
            server
                .request(&request, window.now())
                .unwrap_or_else(|| server.finish(&request, window.now(), refuse))
        };
        let conflict = matches!(reply, Reply::Response { status: 409, .. })
            && audit.working.as_ref().is_some_and(|r| r.id == request.id);
        audit.deliver(window, &work, &request, reply);
        window.pump(world)?;
        if let Some(working) = audit.working.take() {
            audit.conflict |= conflict;
            audit.trace.push(format!("finish {} after retry; 409={conflict}", working.id));
            let _ = server.finish(&working, window.now(), false);
        }
        audit.inspect(window, index, server);
    }
    Ok(())
}

fn stopped(mut audit: Audit, why: &str) -> Result<Report, String> {
    audit.trace.push(why.into());
    if audit.fault.is_some() {
        Ok(Report { fault: audit.fault, trace: audit.trace })
    } else {
        Err(why.into())
    }
}
