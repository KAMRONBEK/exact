use super::engine::{Plans, Window, EPOCH};
use super::Input;
use crate::{replay, walk::Context, world::World};
use contract_syntax::{Step, TapForm, TestDecl};
use exact_core_engine::HttpOwner;
use exact_core_plan::RootSettings;
use exact_engine_api::{Answered, Cause, Engine, Event, Question, Reply, Turn, Verdict};
use exact_kept_store::Memory;
use exact_plan::{SlotsId, Value};
use exact_session::api::{Answer, Input as RecordedInput, Op, Range};
use exact_session::test_driver::{stored, CompileMode, Hit, Settings, TestApp, TestResult};
use std::sync::Arc;

pub(super) fn sending(test: &TestDecl, run: &TestResult, name: &str) -> Option<(usize, usize)> {
    let sent = run.turns.iter().position(|t| t.issued.iter().any(|w| w.target == name))?;
    let press =
        run.turns[..=sent].iter().rposition(|t| matches!(t.input, RecordedInput::Press { .. }))?;
    let presses = run.turns[..=press]
        .iter()
        .filter(|t| matches!(t.input, RecordedInput::Press { .. }))
        .count();
    test.steps
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s, Step::Tap { .. }))
        .nth(presses.checked_sub(1)?)
        .map(|(i, _)| (i, press))
        .or_else(|| test.steps.len().checked_sub(1).map(|i| (i, press)))
}

pub(super) struct Read {
    pub(super) source: String,
    pub(super) args: Vec<Value>,
    reply: Reply,
}

pub(super) struct Prefix {
    pub(super) turns: Vec<Turn>,
    pub(super) inputs: Vec<String>,
    hits: Vec<Hit>,
    stored: Vec<(SlotsId, Value)>,
    paths: Vec<String>,
    pub(super) state: Vec<String>,
    key: u64,
    router: String,
    url: String,
    pub(super) reads: Vec<Read>,
}

impl Prefix {
    pub fn new(
        test: &TestDecl,
        (stop, press): (usize, usize),
        run: &TestResult,
        app: TestApp<'_>,
        plans: &Plans,
        ctx: &Context<'_>,
        world: &mut World,
        name: &str,
    ) -> Result<(Self, Vec<Input>), String> {
        let plan = ctx.plan;
        let mut initial = Vec::new();
        for step in &test.steps[..=stop] {
            let supported = match step {
                Step::At { .. }
                | Step::BeforeData { .. }
                | Step::FailFetch { .. }
                | Step::DeferFetch { .. }
                | Step::ReleaseFetch { .. }
                | Step::Type { .. }
                | Step::Back { .. } => true,
                Step::AnswerFetch { parts, .. } => parts.is_none(),
                Step::Tap { form, modifiers, .. } => {
                    *form == TapForm::Press && modifiers.is_empty()
                }
                Step::Clock { arg, .. } => arg == "data",
                Step::Stored { name, value, .. } => {
                    let text = stored(plan, name, value, "grid prefix")?;
                    let (i, slot) = plan
                        .slots
                        .iter()
                        .enumerate()
                        .find(|(_, s)| s.owner.is_none() && plan.str(s.name) == name)
                        .ok_or("no stored slot")?;
                    if !slot.persist {
                        return Err(format!("cannot replay Stored at line {}", step.span().line));
                    }
                    let value = exact_plan_observe::restore(plan, slot.ty, text.as_bytes())
                        .ok_or("cannot decode stored value")?;
                    initial.push((SlotsId(i as u32), value));
                    true
                }
                _ => step.kind().starts_with("Expect"),
            };
            if !supported {
                return Err(format!("cannot replay {} at line {}", step.kind(), step.span().line));
            }
        }
        let mut before = test.clone();
        before.steps.truncate(stop);
        let paths = plan
            .slots
            .iter()
            .filter_map(|s| s.owner.is_none().then(|| plan.str(s.name).to_owned()))
            .collect::<Vec<_>>();
        let mode = app.platform.map_or(CompileMode::Authored, CompileMode::AuthoredFor);
        let ((turns, state, key, url), _) = app
            .run(&before, mode, |client, result| {
                if let Some((span, why)) = result.unknown {
                    return Err(format!("line {}: {why}", span.line));
                }
                let Answer::Record(record) =
                    client.call(Op::Record(Range::Since(None))).map_err(|r| r.message)?
                else {
                    return Err("no prefix record".into());
                };
                if record.len() != press
                    || record.iter().zip(&run.turns[..press]).any(|(a, b)| {
                        (&a.input, &a.writes, &a.url, &a.commit, a.arrival)
                            != (&b.input, &b.writes, &b.url, &b.commit, b.arrival)
                    })
                {
                    return Err("the prefix differs from the passing authored run".into());
                }
                let read = exact_session_host::StateRead {
                    paths: paths.clone(),
                    schema: exact_plan_observe::state_schema(plan)?,
                };
                let Answer::State(state) = client.call(Op::State(read)).map_err(|r| r.message)?
                else {
                    return Err("no prefix state".into());
                };
                Ok((client.turns(0), state?, replay::observe(client, ctx)?.key, client.url()))
            })
            .map_err(|(span, why)| format!("line {}: {why}", span.line))?;
        let mut prefix = Self {
            inputs: run.turns[..=press].iter().map(|t| t.input.to_string()).collect(),
            turns,
            hits: run.hits.clone(),
            stored: initial,
            paths,
            state,
            key,
            router: ctx.router.into(),
            url,
            reads: Vec::new(),
        };
        let mut window = plans.window(false, Memory::new(17), 701, EPOCH)?;
        prefix.reads = prefix.replay(&mut window, world)?.1;
        let Step::Tap { target, .. } = &test.steps[stop] else {
            return Err("the sending step is not a press".into());
        };
        let node = match window.core.sync(Question::Find { test_id: target.clone() }) {
            Ok(Answered::Node(Some(node))) => node,
            _ => *window.core.named_controls(target)?.first().ok_or("no sending control")?,
        };
        if !window.input(&Input::Press(node))? {
            return Err("the sending press did not replay".into());
        }
        window.pump(world)?;
        if !window.events().iter().any(|e| matches!(e, exact_core_engine::KeptEvent::Send { mutation, .. } if mutation == name)) {
            return Err("the authored press does not send this mutation in the grid".into());
        }
        let path = vec![Input::Open(prefix.url.clone()), Input::Press(node)];
        Ok((prefix, path))
    }

    pub fn replay(
        &self,
        window: &mut Window,
        world: &mut World,
    ) -> Result<(Arc<Settings>, Vec<Read>), String> {
        world.reset();
        let settings = Arc::new(Settings::default());
        for (slot, value) in &self.stored {
            settings.save(window.core.plan(), *slot, value);
        }
        window.core.set_root_settings(settings.clone());
        let mut reads = Vec::new();
        for turn in &self.turns {
            let core = &mut window.core;
            let verdict = match &turn.cause {
                Cause::Open(url) => {
                    core.open(url).map_err(|r| r.detail)?;
                    Verdict::Accepted
                }
                Cause::Event(
                    event @ (Event::Press { .. }
                    | Event::Text { .. }
                    | Event::Back
                    | Event::Clock { by_ms: Some(0.) }),
                ) => core.replay_event(event.clone(), turn.arrival),
                Cause::Deliver(ticket) => {
                    let hit =
                        self.hits.iter().find(|h| h.work.capability.ticket == *ticket).ok_or_else(
                            || format!("cannot replay delivery {ticket} at turn {}", turn.index),
                        )?;
                    let work =
                        window.work.pending.remove(ticket).ok_or("prefix request is absent")?;
                    let expected = &hit.work;
                    if work.method != expected.method
                        || work.url != expected.url
                        || work.body != expected.body
                        || work.headers != expected.headers
                        || work.target != expected.target
                        || work.forced != expected.forced
                        || work.cacheable != expected.cacheable
                    {
                        return Err("the prefix request differs from the authored request".into());
                    }
                    if let Some(HttpOwner::Resource(source)) = core.http_owner(&work.capability) {
                        let args =
                            core.resource_args_by_name(&work.target).ok_or("no read arguments")?;
                        reads.push(Read {
                            source: source.into(),
                            args: args.to_vec(),
                            reply: hit.reply.clone(),
                        });
                    }
                    core.replay_delivery(&work.capability, hit.reply.clone(), turn.arrival)
                }
                other => return Err(format!("cannot replay turn {}: {other:?}", turn.index)),
            };
            window.pump(world)?;
            if verdict != turn.verdict {
                return Err(format!("prefix turn {}: {verdict:?}", turn.index));
            }
        }
        if window.core.turns(0) != self.turns {
            return Err("the prefix turns differ from the authored run".into());
        }

        let core = &window.core;
        let writes = core.turns(0).into_iter().flat_map(|t| t.writes).map(|w| (w.slot, w.value));
        let observed = crate::key::observe(
            core.url(),
            crate::key::Schema::of(core.plan()).read(core),
            writes,
            window.work.key(),
            None,
            &self.router,
            vec![],
        )?;
        if window.core.state(&self.paths)? != self.state || observed.key != self.key {
            return Err("prefix state differs before the sending press".into());
        }
        Ok((settings, reads))
    }

    pub fn reopen(
        &self,
        window: &mut Window,
        world: &mut World,
        settings: Arc<Settings>,
    ) -> Result<(), String> {
        window.core.set_root_settings(settings);
        window.core.open(&self.url).map_err(|r| r.detail)?;
        for _ in 0..64 {
            window.pump(world)?;
            let answer = window.work.pending.iter().find_map(|(&ticket, work)| {
                let HttpOwner::Resource(source) = window.core.http_owner(&work.capability)? else {
                    return None;
                };
                let args = window.core.resource_args_by_name(&work.target)?;
                let answer =
                    self.reads.iter().rev().find(|r| r.source == source && r.args == args)?;
                Some((ticket, answer.reply.clone()))
            });
            let Some((ticket, reply)) = answer else {
                return Ok(());
            };
            let work =
                window.work.pending.remove(&ticket).ok_or("the repeated read disappeared")?;
            window.core.deliver(&work.capability, reply);
        }
        Err("the repeated prefix reads do not settle".into())
    }
}
