//! Rebuild a session from the journal and check the replay before adopting it.
use super::*;

impl<E: Carries + crate::Resolved + crate::Provenance> State<E> {
    /// Replay to turn `n` and between-turn call `cursor`, from the app the engine's maker
    /// reads, and take the result if it reproduces the journal.
    pub(super) fn rebuild_with_session(
        &mut self,
        n: usize,
        cursor: usize,
        restore: Option<&str>,
        commit: Option<(crate::edit::Staged, bool)>,
        compile_session: Option<&mut contract::CompileSession>,
    ) -> Result<Answer, Refused> {
        let not = |message: String| Refused::new(Code::NotReproduced, message);
        let replay_design = commit
            .as_ref()
            .is_none_or(|(_, replay_design)| *replay_design);
        let was = self.engine.turns(0);
        let (mut fresh, mut books, mut seen, mounts) = self
            .replay(n, cursor, replay_design, &was, compile_session)
            .map_err(not)?;
        let now = fresh.turns(0);
        let (prefix, suffix) = was.split_at(n.min(was.len()));
        let changed = "; the app or the engine changed since";
        if let Some(i) = (0..n.max(now.len())).find(|&i| prefix.get(i) != now.get(i)) {
            let (now, was) = (now.get(i), prefix.get(i));
            return Err(not(format!(
                "turn {i} replays as {now:?}, not {was:?}{changed}"
            )));
        }
        for (t, (_, seen)) in &mut books.held {
            let old = self.books.held.get(t);
            if let Some((_, released)) = old {
                seen.capability.generation = released.capability.generation;
                if seen == released {
                    continue;
                }
            }
            return Err(not(format!(
                "request {t} replays as {seen:?}, not {:?}{changed}",
                old.map(|h| &h.1)
            )));
        }
        let url = prefix.last().map_or("", |t| t.url.as_str());
        let fresh_url = fresh.url();
        if fresh_url != url {
            return Err(not(format!(
                "the replay ends at {fresh_url}, not {url}{changed}"
            )));
        }
        let board = commit
            .is_none()
            .then(|| self.replay_board(cursor))
            .transpose()?;
        if let Some((staged, _)) = commit {
            self.check_saved_design().map_err(not)?;
            staged
                .commit()
                .map_err(|error| Refused::new(Code::Malformed, error))?;
        }
        if let Some(checkpoint) = restore {
            for release in self.abandoned_requests(&books, n, suffix, checkpoint) {
                self.abandoned.insert(release);
            }
            #[cfg(test)]
            if self.generation_seed == Some(tests::GenerationSeed::KeepStamp) {
                self.restore_generation = self
                    .books
                    .held
                    .values()
                    .next()
                    .map(|(_, work)| work.capability.generation);
            }
        }
        self.legacy_reoffered
            .retain(|ticket| books.held.contains_key(ticket));
        self.legacy_offers.clear();
        self.saved_calls
            .retain(|ticket, _| books.held.contains_key(ticket));
        for entry in &self.journal[n..] {
            if let Entry::Deliver(ticket, Some(reply)) = entry {
                if books.outstanding.contains(ticket) && books.is_call(ticket) {
                    self.saved_calls.insert(*ticket, reply.clone());
                }
            }
        }
        self.dispatched_calls
            .retain(|ticket| books.held.contains_key(ticket));
        self.browsers
            .retain(|ticket| books.outstanding.contains(ticket));
        self.withheld.retain(|t| books.outstanding.contains(t));
        self.sends.retain_live(&books.outstanding, |_, _| {});
        self.fetches.retain_live(&books.outstanding);
        self.asked = books
            .outstanding
            .iter()
            .filter(|ticket| {
                books.is_call(ticket)
                    && (!self.dispatched_calls.contains(ticket)
                        || self.saved_calls.contains_key(ticket))
            })
            .copied()
            .collect();
        if let Some(board) = board {
            self.board = board;
        }
        let reset = fresh.finish_journal_replay();
        if reset {
            seen = Revisions::default();
        }
        (self.engine, self.books) = (fresh, books);
        self.state_schema = None;
        // Mounts are cited by the rebuilt plan's sites and uses, which a source change renumbers.
        self.mounts = mounts;
        self.shown = Self::scene_of(&self.engine);
        self.journal.truncate(n);
        self.between.truncate(cursor);
        self.between_cache.set(None);
        if reset {
            self.between.push((n, Between::ResetPresentation));
        }
        self.source_shifts.retain(|(at, _)| *at <= cursor);
        self.authored = self.app.as_deref().map(crate::authored::Sources::read);
        self.digests.truncate(n + 1);
        self.revisions.truncate(n);
        shrink!(self.journal, self.between, self.source_shifts);
        shrink!(self.digests, self.revisions);
        self.seen = seen;
        (self.work, self.cancelled) = (self.books.outstanding(), vec![]);
        #[cfg(test)]
        if self.seed == Some(crate::calls_tests::Seed::ReopenAsks) {
            let calls = self.books.held.keys().filter(|t| self.books.is_call(t));
            self.asked = calls.copied().collect();
        }
        Ok(Answer::Url(fresh_url))
    }
    pub(super) fn replay(
        &self,
        n: usize,
        cursor: usize,
        replay_design: bool,
        original_turns: &[Turn],
        mut compile_session: Option<&mut contract::CompileSession>,
    ) -> Result<(E, Books<E::Capability>, Revisions, Vec<Mounts>), String> {
        #[cfg(test)]
        let cursor = self
            .ignore_cursor
            .then_some(self.between.len())
            .unwrap_or(cursor);
        #[cfg(test)]
        if let Some(hook) = &self.before_replay {
            hook();
        }
        let made = compile_session
            .as_deref_mut()
            .zip(self.app.as_deref())
            .and_then(|(session, app)| self.engine.from_session(session, app));
        let (mut engine, mut books, mut seen) = (
            made.unwrap_or_else(&self.make)?,
            Books::new(),
            Revisions::default(),
        );
        if let Some(generation) = self.engine.scene_generation() {
            engine.restore_scene_generation(generation);
        }
        let (mut taken, mut applied) = (None::<exact_engine_api::Acknowledgement>, None);
        let (mut mounts, mut shown, mut b_idx) = (Vec::with_capacity(n), Vec::new(), 0);
        for i in 0..=n {
            while b_idx < cursor && self.between[b_idx].0 == i {
                let record = &self.between[b_idx].1;
                b_idx += 1;
                let Some(op) = record.call() else {
                    if engine.finish_journal_replay() {
                        (taken, applied) = (None, None);
                        seen = Revisions::default();
                    }
                    continue;
                };
                match op {
                    Op::TakeRevision => {
                        if let Some(revision) = engine.take_revision()? {
                            let h = revision.header;
                            seen.engine = h.revision;
                            taken = Some(exact_engine_api::Acknowledgement::new(
                                h.session,
                                h.revision,
                                h.generation,
                            ));
                        }
                    }
                    Op::TestPreference { name, value } => {
                        let verdict = engine.test_preference(name, value);
                        if !matches!(verdict, Verdict::Accepted | Verdict::Idle) {
                            return Err(format!(
                                "preference {name} before turn {i} replays as {verdict:?}"
                            ));
                        }
                    }
                    Op::Resize(_) | Op::TestViewport(..) => {
                        let Between::Resize(_, arrival) = record else {
                            unreachable!("a viewport record")
                        };
                        let (verdict, _) = between::resize(&mut engine, op, *arrival);
                        if verdict != Verdict::Accepted {
                            return Err(format!("resize before turn {i} replays as {verdict:?}"));
                        }
                    }
                    Op::Refuse(recorded) => {
                        if taken.is_some_and(|s| {
                            s.revision == recorded.revision && engine.refuse(s) == Verdict::Accepted
                        }) {
                            taken = None;
                        }
                    }
                    Op::Acknowledge(recorded) => {
                        if let Some(stamp) = taken
                            .into_iter()
                            .chain(applied)
                            .find(|stamp| stamp.revision == recorded.revision)
                        {
                            if engine.acknowledge(stamp) == Verdict::Accepted {
                                seen.presented = stamp.revision;
                                applied = Some(stamp);
                                if taken == Some(stamp) {
                                    taken = None;
                                }
                            }
                        }
                    }
                    Op::Sync(edit) if replay_design => {
                        if let (
                            exact_engine_api::Question::SetToken { name, value },
                            Some(session),
                        ) = (edit, compile_session.as_deref_mut())
                        {
                            if let Some(res) = engine.replay_design_token(session, name, value) {
                                res.map_err(|v| format!("an edit replays as {v:?}"))?;
                                books.take(&mut engine, None, None);
                                continue;
                            }
                        }
                        engine
                            .sync(edit.clone())
                            .map_err(|v| format!("an edit replays as {v:?}"))?;
                    }
                    // An edit candidate already includes the accepted source and design.
                    Op::Sync(_) | Op::SetStyle { .. } | Op::Studio { .. } => {}
                    _ => unreachable!("only host operations and edits are recorded"),
                }
                books.take(&mut engine, None, None);
            }
            if i == n {
                break;
            }
            match &self.journal[i] {
                Entry::Open(url) => {
                    let _ = engine.open(url);
                }
                Entry::SecureInput => {
                    return Err(format!(
                        "turn {i} is secure field input. Reopen a checkpoint before it"
                    ));
                }
                Entry::Event(event, arrival) => {
                    let admitted_observation = matches!(event, Event::Observed { .. })
                        && original_turns.get(i).is_some_and(|turn| {
                            // These outcomes reached the live publisher's generation check.
                            matches!(
                                turn.verdict,
                                Verdict::Accepted | Verdict::CommitRefused | Verdict::Dropped
                            )
                        });
                    engine.replay_event(event.clone(), *arrival, admitted_observation);
                }
                Entry::Clock(firing) => {
                    let verdict = engine.replay_clock_step(firing);
                    if !matches!(verdict, Verdict::Accepted | Verdict::CommitRefused) {
                        return Err(format!("clock step in turn {i} replays as {verdict:?}"));
                    }
                }
                #[cfg(test)]
                Entry::Deliver(_, Some(Reply::Called(_)))
                    if self.seed == Some(crate::calls_tests::Seed::ReopenAsks) => {}
                Entry::Deliver(ticket, Some(reply)) => {
                    let held = books.held.get(ticket).map(|h| &h.0);
                    let capability = held.ok_or(format!("turn {i} answers work never released"))?;
                    let arrival = original_turns.get(i).and_then(|turn| turn.arrival);
                    engine.replay_delivery(capability, reply.clone(), arrival);
                    books.outstanding.remove(ticket);
                }
                Entry::Stream(ticket, event) => books.replay_stream(&mut engine, *ticket, event)?,
                Entry::Deliver(_, None) | Entry::Edit => {
                    return Err(format!("turn {i}'s input was not recorded"));
                }
            }
            books.take(&mut engine, None, None);
            mounts.push(match self.mounts.get(i) {
                Some((.., true)) => {
                    let before = std::mem::replace(&mut shown, Self::scene_of(&engine));
                    delta(&before, &shown)
                }
                _ => Mounts::default(),
            });
        }
        Ok((engine, books, seen, mounts))
    }
}
