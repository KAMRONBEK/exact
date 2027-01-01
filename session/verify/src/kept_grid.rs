//! Interrupt one reachable operation of each kept mutation (LLP 1283.000 D5).
mod cell;
pub(crate) mod engine;
mod prefix;
mod server;

use crate::api::{Claim, Evidence, Fact, Replayed, Walked};
use crate::walk::{Context, Input, Seen};
use crate::world::{Released, World};
use exact_core_engine::CoreEngine;
use exact_plan::Plan;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Point {
    BeforeSave,
    AfterSave,
    BytesLeft,
    Working,
    Worked,
    AnswerArrived,
    AnswerSaved,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Interruption {
    Disconnect,
    Late,
    Relaunch,
    Rollback,
    Owner,
    Window,
    SaveFails,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cell(pub Point, pub Interruption);

impl Cell {
    fn all(scoped: bool) -> impl Iterator<Item = Self> {
        use Interruption::*;
        use Point::*;
        // A connection cannot lose an answer that has arrived; an attempt cannot
        // arrive late until it has left. Owner cells need a scoped owner.
        [
            (BeforeSave, &[Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (AfterSave, &[Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (BytesLeft, &[Disconnect, Late, Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (Working, &[Disconnect, Late, Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (Worked, &[Disconnect, Late, Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (AnswerArrived, &[Relaunch, Rollback, Owner, Window, SaveFails][..]),
            (AnswerSaved, &[Relaunch, Rollback, Owner, Window, SaveFails][..]),
        ]
        .into_iter()
        .flat_map(|(point, interruptions)| interruptions.iter().map(move |&i| Cell(point, i)))
        .filter(move |cell| scoped || cell.1 != Owner)
    }
}

#[derive(Default)]
pub struct Checks {
    mutations: BTreeMap<String, Checked>,
    plans: Option<Result<engine::Plans, String>>,
    pub spent: u64,
}

#[derive(Default)]
struct Checked {
    cells: u64,
    start: Option<String>,
    gap: Option<String>,
    violation: Option<(Replayed, String)>,
}

const ASSUMPTION: &str = "the app's server follows LLP 1283.000 D4: claim ids before work, commit the answer with the work, repeat answers and refusals, close ids, and retain them for within; exact verify does not test the app's server";

impl Checks {
    pub fn check<C>(
        &mut self,
        seen: &Seen,
        releases: &Released<C>,
        reached: &CoreEngine,
        world: &mut World,
        ctx: &Context<'_>,
        options: &crate::Options,
        states: u64,
    ) {
        if ctx.plan.kept_mutations.is_empty() || !matches!(seen.path.last(), Some(Input::Press(_)))
        {
            return;
        }
        for (index, row) in ctx.plan.kept_mutations.iter().enumerate() {
            let name = ctx.plan.str(ctx.plan.mutations[row.mutation.0 as usize].name);
            if !releases.latest.iter().any(|t| releases.get(*t).is_some_and(|w| w.target == name))
                || self.mutations.contains_key(name)
            {
                continue;
            }
            self.run(index, &seen.path, reached, world, ctx, options, states);
        }
    }

    fn run(
        &mut self,
        index: usize,
        path: &[Input],
        reached: &CoreEngine,
        world: &mut World,
        ctx: &Context<'_>,
        options: &crate::Options,
        states: u64,
    ) {
        let row = &ctx.plan.kept_mutations[index];
        let name = ctx.plan.str(ctx.plan.mutations[row.mutation.0 as usize].name);
        let checked = self.mutations.entry(name.into()).or_default();
        let plans = match self.plans.get_or_insert_with(|| engine::Plans::new(reached)) {
            Ok(plans) => plans,
            Err(why) => {
                checked.gap.get_or_insert(why.clone());
                return;
            }
        };
        #[cfg(test)]
        {
            plans.seed.set(match options.seed {
                Some(crate::Seed::KeptGrid(seed)) => Some(seed),
                _ => None,
            });
        }
        let scoped = plans.scoped.contains(name);
        for cell in Cell::all(scoped) {
            if let Err(why) = options.wanted() {
                checked.gap.get_or_insert(why);
                break;
            }
            if states + self.spent + 1 >= options.budget {
                checked.gap.get_or_insert("the walk budget leaves interruption cells unrun".into());
                break;
            }
            self.spent += 1;
            let label = format!("kept {name} {cell:?} after {}", crate::facts::joined(path));
            match ctx.probe(&label, || cell::run(plans, index, path, cell, world)) {
                Ok(report) => {
                    checked.cells += 1;
                    if let Some(fault) = report.fault.filter(|_| checked.violation.is_none()) {
                        // Authored steps cannot stop storage or relaunch on its partial
                        // image. Keep the deterministic boundary trace instead.
                        let mut inputs = plans
                            .prefix
                            .as_ref()
                            .map(|p| p.inputs.clone())
                            .unwrap_or_else(|| path.iter().map(ToString::to_string).collect());
                        inputs.push(format!("cell {cell:?}"));
                        self.spent += 1;
                        let again = options.wanted().and_then(|_| {
                            ctx.probe(&format!("replay {label}"), || {
                                cell::run(plans, index, path, cell, world)
                            })
                        });
                        let replay = again.and_then(|again| {
                            Replayed::observed(
                                (&inputs, &Some(fault.clone())),
                                (inputs.clone(), again.fault),
                                report.trace.join("\n"),
                            )
                        });
                        match replay {
                            Ok(replay) => {
                                checked.violation = Some((replay, format!("{label}: {fault}")))
                            }
                            Err(why) => {
                                checked.gap.get_or_insert(format!("{label} cannot replay: {why}"));
                            }
                        }
                    }
                }
                Err(why) => {
                    checked.gap.get_or_insert(format!("{label}: {why}"));
                }
            }
        }
    }

    pub fn authored(
        &mut self,
        test: &contract_syntax::TestDecl,
        run: &exact_session::test_driver::TestResult,
        app: exact_session::test_driver::TestApp<'_>,
        compiled: &exact_core_engine::Compiled,
        ctx: &Context<'_>,
        world: &mut World,
        options: &crate::Options,
        states: u64,
    ) {
        for (index, row) in ctx.plan.kept_mutations.iter().enumerate() {
            let name = ctx.plan.str(ctx.plan.mutations[row.mutation.0 as usize].name);
            if self.mutations.contains_key(name) {
                continue;
            }
            let Some(stop) = prefix::sending(test, run, name) else {
                continue;
            };
            let start = format!("starts at test {:?}, app.test.contract line {}, through the press at line {}; after relaunch, reads repeat the last prefix answer by source and arguments; unmatched reads are withheld", test.name, test.span.line, test.steps[stop.0].span().line);
            let prepared = ctx.probe(&start, || {
                let reached = CoreEngine::compiled_for_verification(compiled, crate::SESSION)?;
                let plans = self
                    .plans
                    .get_or_insert_with(|| engine::Plans::new(&reached))
                    .as_mut()
                    .map_err(|s| s.clone())?;
                let (prefix, path) =
                    prefix::Prefix::new(test, stop, run, app, plans, ctx, world, name)?;
                plans.prefix = Some(prefix);
                Ok::<_, String>((reached, path))
            });
            match prepared {
                Ok((reached, path)) => {
                    self.run(index, &path, &reached, world, ctx, options, states)
                }
                Err(why) => self.mutations.entry(name.into()).or_default().gap = Some(why),
            }
            self.mutations.get_mut(name).unwrap().start = Some(start);
            if let Some(Ok(plans)) = &mut self.plans {
                plans.prefix = None;
            }
        }
    }

    pub fn claims(&self, plan: &Plan, walked: &Walked) -> Vec<Claim> {
        plan.kept_mutations.iter().map(|row| {
            let name = plan.str(plan.mutations[row.mutation.0 as usize].name);
            let empty = Checked::default();
            let checked = self.mutations.get(name).unwrap_or(&empty);
            let assumptions = vec![ASSUMPTION.into()];
            let detail = format!("{} interruption cells for {name}{}", checked.cells, checked.start.as_ref().map_or(String::new(), |start| format!("; {start}")));
            let mut evidence = walked.clone();
            evidence.varied = vec!["seven interruption points and seven interruptions; the grid table omits impossible network cells and owner cells without a scoped owner".into()];
            evidence.fixed = assumptions.clone();
            evidence.fixed.push("the sending press and generated typed answers; Worked/Disconnect and Worked/Relaunch also refuse; without closes, model retention is keep plus 60 s".into());
            evidence.fixed.extend(checked.start.clone());
            let evidence = Evidence::Tested(evidence);
            let claim = if let Some((replay, fault)) = &checked.violation {
                Claim::refuted(Fact::KeptInterruptions, evidence, replay.clone(), format!("{detail}; {fault}"), assumptions)
            } else {
                let gap = checked.gap.clone().or_else(|| (!self.mutations.contains_key(name)).then(|| format!("no reachable press sends {name}; add an authored test that presses to send {name}")));
                match gap {
                    Some(why) => Claim::unknown(Fact::KeptInterruptions, why, detail).assuming(&assumptions),
                    None => Claim::held(Fact::KeptInterruptions, evidence, detail, assumptions),
                }
            };
            claim.for_mutation(name.into())
        }).collect()
    }

    #[cfg(test)]
    fn cells(&self) -> u64 {
        self.mutations.values().map(|m| m.cells).sum()
    }

    #[cfg(test)]
    fn gap(&self) -> Option<&str> {
        self.mutations.values().find_map(|m| m.gap.as_deref())
    }

    #[cfg(test)]
    fn claim(&self, plan: &Plan, walked: &Walked) -> Option<Claim> {
        self.claims(plan, walked).into_iter().next()
    }
}

#[cfg(test)]
pub(crate) mod tests;
