//! The loop that answers a session's requests on the one thread that touches the engine.
use super::*;

pub(super) const FOLDER_MISSING: &str =
    "The app or session folder has been missing for a minute. Restore the app and run exact open again.";

/// How long a reply waits for the carrier to answer the calls its request released.
pub(super) const HOLD: Duration = Duration::from_secs(30);

/// A reply on the engine held while the carrier answers calls, so that a client reads the
/// app with its calls settled; given when none is outstanding, or at its bound.
struct Held {
    seq: u64,
    result: Result<api::Answer, Refused>,
    by: Instant,
    tell: mpsc::Sender<Reply>,
}

fn engine_checkpoint(local: &Option<Live>) -> String {
    local
        .as_ref()
        .map_or_else(|| api::checkpoint(0, digest(0, b"")), |s| s.checkpoint())
}

fn work_checkpoint(local: &Option<Live>, hosts: &hosts::Running, host: &str) -> String {
    if startup::own_engine(Some(host)).is_some() {
        hosts.checkpoint(host)
    } else {
        engine_checkpoint(local)
    }
}

/// The session's one thread that touches the engine.
pub(super) fn serve(mut begun: Begun, mut local: Option<Live>, demand: Option<&Deferred>) {
    let executable = executable::Executable::running();
    let inbox = &begun.inbox;
    let mut hosts = hosts::Running::new(
        begun.hosts.clone(),
        &begun.dir,
        begun.app.as_deref(),
        Some(begun.tell.clone()),
    );
    let turns = |local: &Option<Live>| local.as_ref().map_or(0, |s| s.turns());
    let (mut waiting, mut closing) = (Vec::<Waiting>::new(), None);
    #[cfg(unix)]
    let mut streams = BTreeMap::new();
    let mut handles = handles::Handles::default();
    let mut held = Vec::<Held>::new();
    let reply = |checkpoint: String, seq, result| Reply {
        seq,
        checkpoint,
        result,
    };
    let (mut app_missing, mut dir_missing) = (None, None);
    let mut gone = |now| {
        begun
            .app
            .as_ref()
            .is_some_and(|app| folder_gone(app, &mut app_missing, now))
            || folder_gone(&begun.dir, &mut dir_missing, now)
    };
    #[cfg(unix)]
    let mut check_at = begun.ending.as_ref().map(|_| Instant::now());
    #[cfg(not(unix))]
    let mut check_at: Option<Instant> = None;
    let mut removed = false;
    loop {
        let now = Instant::now();
        if check_at.is_some_and(|at| now >= at) {
            if gone(now) {
                removed = true;
                break;
            }
            check_at = Some(now + Duration::from_secs(10));
        }
        let waits = !waiting.is_empty() || !held.is_empty();
        let quiet_at = (local.as_ref().filter(|_| waits)).and_then(|s| s.next_quiet());
        let soonest = (waiting.iter().map(|w| w.next))
            .chain(held.iter().map(|h| h.by))
            .chain(quiet_at)
            .chain(handles.deadline())
            .chain(check_at)
            .min();
        let before = (turns(&local), hosts.sent);
        let mut response = None;
        let msg = match soonest {
            Some(by) => inbox.recv_timeout(by.saturating_duration_since(Instant::now())),
            None => inbox.recv().map_err(|_| Woke::Disconnected),
        };
        if let Ok(Msg::Call(seq, Ok(op), tell)) = &msg {
            if let Op::VerifierExecutable { path } = op {
                // A program that cannot be read is not confirmed.
                let same = executable
                    .as_ref()
                    .is_ok_and(|ours| ours.is(path).unwrap_or(false));
                let answer = Ok(api::Answer::VerifierExecutable(same));
                let _ = tell.send(reply(engine_checkpoint(&local), *seq, answer));
                continue;
            }
            if hosts.needs_host(op) {
                let error = Refused::new(
                    Code::Busy,
                    "Two apps are shared. Give a host, ios or macos.",
                );
                let _ = tell.send(reply(engine_checkpoint(&local), *seq, Err(error)));
                continue;
            }
            let platform = match op {
                Op::RunAs(name) => {
                    let known = crate::platform(name);
                    if known.is_none() {
                        let why = format!("unknown platform `{name}`");
                        let error = Refused::new(Code::Malformed, why);
                        let _ = tell.send(reply(engine_checkpoint(&local), *seq, Err(error)));
                        continue;
                    }
                    known
                }
                _ => None,
            };
            if local.is_none()
                && handles::Handles::target(op).is_none()
                && !matches!(op, Op::StartVerify(_) | Op::Handles | Op::WaitHandle { .. })
            {
                begun.compile_mode = CompileMode::development(platform);
                match demand.expect("deferred engine")(&begun) {
                    Ok(engine) => local = Some(engine),
                    Err(why) => {
                        let error = Refused::new(
                            Code::Engine,
                            format!("the hostless engine refused the app: {why}"),
                        );
                        let _ = tell.send(reply(String::new(), *seq, Err(error)));
                        continue;
                    }
                }
            }
        }

        let checkpoint = |host: &str| work_checkpoint(&local, &hosts, host);
        let fixed = || {
            local
                .as_ref()
                .and_then(|s| s.fixed())
                .map(|why| Refused::new(Code::EditRefused, why))
        };
        let withheld = |op: &Op| handles.blocked(op).or_else(|| hosts.withheld(op));
        match msg {
            #[cfg(test)]
            Ok(Msg::CheckFolders(now)) => {
                if gone(now) {
                    removed = true;
                    break;
                }
            }
            Ok(Msg::Opened(handle, task, verdict, finished)) => {
                hosts.adopt(*task);
                handles.finish(&handle, verdict, finished)
            }
            Ok(Msg::Verified(handle, verdict, finished)) => {
                handles.finish(&handle, verdict, finished)
            }
            Ok(Msg::Call(seq, Ok(Op::StartVerify(request)), tell)) => {
                let result = handles
                    .verify(
                        begun.verifier.as_ref(),
                        begun.app.as_deref(),
                        hosts.dir(),
                        request,
                        hosts.owner(),
                    )
                    .map(api::Answer::Handle);
                let _ = tell.send(reply(engine_checkpoint(&local), seq, result));
            }
            Ok(Msg::Call(seq, Ok(op), tell)) if withheld(&op).is_some() => {
                let err = Err(withheld(&op).expect("withheld"));
                let host = handles::Handles::target(&op).expect("a withheld host");
                let _ = tell.send(reply(checkpoint(host), seq, err));
            }
            Ok(Msg::Call(
                seq,
                Ok(op @ (Op::StartOpen { .. } | Op::StartLiveOpen { .. })),
                tell,
            )) => {
                let (host, url, live) = match op {
                    Op::StartOpen { host, url } => (host, url, false),
                    Op::StartLiveOpen { host, url } => (host, url, true),
                    _ => unreachable!(),
                };
                let checkpoint = checkpoint(&host);
                let owner = hosts.owner();
                let result = handles
                    .start(&mut hosts, host, url, live, owner)
                    .map(api::Answer::Handle);
                let _ = tell.send(reply(checkpoint, seq, result));
            }
            Ok(Msg::Call(seq, Ok(Op::Handles), tell)) => {
                let result = handles.list().map(api::Answer::Handles);
                let _ = tell.send(reply(engine_checkpoint(&local), seq, result));
            }
            Ok(Msg::Call(seq, Ok(Op::WaitHandle { handle, within_ms }), tell)) => {
                handles.wait(seq, handle, within_ms, tell, checkpoint)
            }
            #[cfg(unix)]
            Ok(Msg::Attach(id, stream)) => drop(streams.insert(id, stream)),
            Ok(wake @ (Msg::Carried | Msg::Collected)) => {
                if let Some(state) = local.as_mut() {
                    state.wake(wake);
                }
            }
            Ok(Msg::Hosted(name, key)) => hosts.hear(&name, &key, &mut waiting),
            Ok(Msg::CheckHostJournal(name, index, sample, tell)) => {
                let _ = tell.send(hosts.check_host_journal(&name, index, &sample));
            }
            #[cfg(unix)]
            Ok(Msg::Detach(id, owner)) => {
                streams.remove(&id);
                if let Some(owner) = owner {
                    hosts.release(owner);
                    // Nothing asked this session for more than to hold that app.
                    let idle = local.is_none() && hosts.is_empty() && handles.is_empty();
                    if idle && streams.is_empty() {
                        break;
                    }
                }
            }
            Ok(Msg::Close(close)) => {
                closing = Some(close);
                break;
            }
            Ok(Msg::Call(
                seq,
                Ok(Op::Wait {
                    mut until,
                    within_ms,
                    host,
                }),
                tell,
            )) => {
                let bound = Duration::from_millis(within_ms);
                let by =
                    (within_ms <= api::LONGEST_WAIT_MS).then(|| Instant::now().checked_add(bound));
                let mut next = Instant::now();
                let admitted = match host.as_deref() {
                    Some(name) => hosts.admit_wait(name, &mut until),
                    None => {
                        let engine = local.as_mut().expect("engine wait");
                        engine.admit_wait(&until).map(|()| None)
                    }
                };
                let checkpoint = || {
                    host.as_deref()
                        .map_or_else(|| engine_checkpoint(&local), |h| hosts.checkpoint(h))
                };
                let once = within_ms == 0;
                let by = by.flatten();
                let first = match (admitted, by) {
                    (Err(why), _) => Some(Err(why)),
                    (Ok(Some(first)), Some(by)) => admission_answer(first, once, by, &mut next),
                    _ => None,
                };
                match (first, by) {
                    (Some(answer), _) => {
                        let _ = tell.send(reply(checkpoint(), seq, answer));
                    }
                    (None, Some(by)) => {
                        if let Some(faults) = &begun.test_faults {
                            local
                                .as_mut()
                                .expect("test engine")
                                .release_data(&until, faults);
                        }
                        #[cfg(all(test, unix))]
                        if close_tests::remove_before_poll(&begun.dir) {
                            let now = Instant::now();
                            gone(now - Duration::from_secs(60));
                            check_at = Some(now + Duration::from_millis(1));
                        }
                        waiting.push(Waiting {
                            seq,
                            host,
                            next,
                            until,
                            by,
                            once,
                            tell,
                        });
                    }
                    (_, None) => {
                        let msg = format!(
                            "a bound of {within_ms} ms is over {} ms",
                            api::LONGEST_WAIT_MS
                        );
                        let _ = tell.send(reply(
                            checkpoint(),
                            seq,
                            Err(Refused::new(Code::Malformed, msg)),
                        ));
                    }
                }
            }
            Ok(Msg::Edit(seq, host, record, tell, permit)) => {
                let result = match fixed().or_else(|| handles.blocked_host(&host)) {
                    Some(why) => Err(why),
                    None => hosts.checked_edit(&host, record, &permit),
                };
                let _ = tell.send(reply(hosts.checkpoint(&host), seq, result));
            }
            Ok(Msg::Call(seq, op, tell)) => {
                let mut refused_host = None;
                let op = op.and_then(|op| {
                    if let Some(why) = fixed().filter(|_| origin::writes(&op)) {
                        refused_host = handles::Handles::target(&op)
                            .filter(|h| is_web(h))
                            .map(str::to_owned);
                        return Err(why);
                    }
                    Ok(op)
                });
                let (result, host) = match op {
                    Ok(Op::Why(subject)) if subject.ends_with("/publication") => (
                        Ok(api::Answer::Why(hosts.why_build(&subject).map(Box::new))),
                        subject
                            .strip_suffix("/publication")
                            .filter(|h| is_web(h) || is_ios(h))
                            .map(str::to_owned),
                    ),
                    Ok(Op::Selection {
                        host: Some(host),
                        query,
                    }) => (hosts.selection(&host, query), Some(host)),
                    Ok(Op::EditStyle {
                        host: Some(host),
                        test_id,
                        property,
                        value,
                        expect,
                    }) => (
                        hosts.edit_style(&host, test_id, property, value, expect.as_deref(), None),
                        Some(host),
                    ),
                    Ok(Op::EditHostToken {
                        host,
                        name,
                        value,
                        range,
                    }) => {
                        let rec = exact_session_host::Record::SetToken { name, value, range };
                        (hosts.edit_token(&host, rec, None), Some(host))
                    }
                    Ok(Op::UndoHost { host, expect }) => {
                        (hosts.undo(&host, expect.as_deref()), Some(host))
                    }
                    Ok(Op::Host { host, record }) => (hosts.record(&host, record), Some(host)),
                    Ok(Op::RequestsBefore { host, .. }) => {
                        let requests = exact_session_host::Record::Requests;
                        (
                            hosts.drive(&host, requests).and_then(hosts::host_said),
                            Some(host),
                        )
                    }
                    Ok(Op::Attach(app)) => {
                        let host = app.host.clone();
                        (
                            hosts.attach(app).map(|()| api::Answer::Attached),
                            Some(host),
                        )
                    }
                    Ok(Op::ReopenHost { host, checkpoint }) => {
                        (hosts.reopen(&host, &checkpoint), Some(host))
                    }
                    op => (
                        op.and_then(|op| local.as_mut().expect("engine operation").handle(op)),
                        refused_host,
                    ),
                };
                response = Some((seq, result, host, tell));
            }
            Err(Woke::Timeout) => {}
            Err(Woke::Disconnected) => break,
        }
        let quiet = local
            .as_mut()
            .is_none_or(|s| s.settle(begun.test_faults.as_ref()));
        if let Some((seq, result, host, tell)) = response {
            if host.is_none() && !quiet {
                held.push(Held {
                    seq,
                    result,
                    by: Instant::now() + HOLD,
                    tell,
                });
            } else {
                let checkpoint = (host.as_deref())
                    .map_or_else(|| engine_checkpoint(&local), |h| hosts.checkpoint(h));
                let _ = tell.send(reply(checkpoint, seq, result));
            }
        }
        let now = Instant::now();
        for h in held.extract_if(.., |h| quiet || h.by <= now) {
            let _ = h
                .tell
                .send(reply(engine_checkpoint(&local), h.seq, h.result));
        }
        handles.wake(|host| work_checkpoint(&local, &hosts, host));
        // Reading one wait can deliver a carrier reply after another wait was checked.
        let mut observed = before;
        loop {
            let current = (turns(&local), hosts.sent);
            let moved = current != observed;
            let now = Instant::now();
            waiting.retain_mut(|w| {
                if let Some(host) = w.host.as_deref() {
                    if let Some(busy) = handles.blocked_host(host) {
                        if w.by > now {
                            w.next = w.by;
                            return true;
                        }
                        let _ = w.tell.send(reply(hosts.checkpoint(host), w.seq, Err(busy)));
                        return false;
                    }
                }
                // A deferred reply can finish the last call without committing a turn.
                let data_ready = quiet && matches!(w.until, api::Until::TestData);
                if !moved && !data_ready && w.next > now {
                    return true;
                }
                let began = Instant::now();
                let held = match &w.host {
                    None => match local.as_mut().expect("engine wait").holds(&w.until) {
                        Ok(seen) => hosts::Hold::Met(seen),
                        Err(last) => hosts::Hold::Pending(last),
                    },
                    Some(host) => hosts.holds(host, &w.until, (!w.once).then_some(w.by)),
                };
                // On live time a reading that ends after the bound is the last one.
                let live = w.host.as_deref().is_some_and(|host| hosts.live(host));
                let now = if live { Instant::now() } else { now };
                let answer = match held {
                    hosts::Hold::Met(seen) => Ok(api::Answer::Held(seen)),
                    hosts::Hold::Refused(refused) => Err(refused),
                    hosts::Hold::Pending(last) if w.by <= now => Err(missed(&last)),
                    hosts::Hold::Pending(_) => {
                        w.next = if live {
                            next_live_reading(began, now, w.by)
                        } else {
                            w.by
                        };
                        return true;
                    }
                };
                let checkpoint = (w.host.as_deref())
                    .map_or_else(|| engine_checkpoint(&local), |h| hosts.checkpoint(h));
                let _ = w.tell.send(reply(checkpoint, w.seq, answer));
                false
            });
            if hosts.sent == current.1 {
                break;
            }
            observed = current;
        }
    }
    if removed {
        let why = FOLDER_MISSING;
        handles.refuse_waits(why);
        for w in waiting.drain(..) {
            let _ = w.tell.send(refused(w.seq, Code::Closed, why));
        }
        for h in held.drain(..) {
            let _ = h.tell.send(refused(h.seq, Code::Closed, why));
        }
    }
    handles.join();
    for msg in inbox.try_iter() {
        match msg {
            #[cfg(unix)]
            Msg::Detach(id, _) => {
                streams.remove(&id);
            }
            Msg::Opened(handle, task, verdict, finished) => {
                hosts.adopt(*task);
                handles.finish(&handle, verdict, finished);
            }
            Msg::Verified(handle, verdict, finished) => handles.finish(&handle, verdict, finished),
            _ => {}
        }
    }
    if let Some(state) = &mut local {
        state.close_board();
    }
    let ended = hosts.close();
    for w in waiting {
        let _ = w.tell.send(refused(w.seq, Code::Closed, CLOSED));
    }
    for h in held {
        let _ = h
            .tell
            .send(reply(engine_checkpoint(&local), h.seq, h.result));
    }
    // Each connection reads its end and stops; a reply already given is still written.
    #[cfg(unix)]
    for stream in streams.values() {
        let _ = stream.shutdown(std::net::Shutdown::Read);
    }
    #[cfg(unix)]
    if removed {
        // Detach follows the last write. Give all writers one shared close bound.
        let until = Instant::now() + connection::CLOSE_WRITE_BOUND;
        while !streams.is_empty() && Instant::now() < until {
            match inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Msg::Detach(id, _)) => {
                    streams.remove(&id);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    // A request arriving from here on is refused at once, and a client waiting on a
    // handle is answered `Closed`, neither left to wait out the end.
    drop(begun.inbox);
    drop(handles);
    let result = match local.as_mut().map(|s| s.end()).unwrap_or_default() {
        left if left.unsaved > 0 || left.unstored_replies > 0 || left.store_close.is_some() => {
            api::Answer::Unsaved {
                hosts: ended,
                ended: left,
            }
        }
        _ => api::Answer::Closed(ended),
    };
    // The checkpoint after the end: the record's last turn, which the end's deliveries to
    // the engine do not extend.
    let checkpoint = local.map(|s| s.checkpoint()).unwrap_or_default();
    #[cfg(unix)]
    drop(begun.ending);
    if removed || closing.is_some() {
        let _ = std::fs::remove_dir(&begun.dir);
    }
    if let Some(close) = closing {
        let reply = reply(checkpoint, close.seq, Ok(result));
        close.answer(reply);
    }
}
