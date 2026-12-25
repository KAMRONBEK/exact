use super::{values::Remedy, Bound, Input, Pass, Site, SiteBound, Visits};
use crate::{LowerError, Sites};
use contract_syntax::Span;
use contract_types::Checked;
use exact_plan::{Plan, RegionKind, StrId};
use std::collections::{HashMap, HashSet};

const INCOMPLETE_REMEDY: &str = " This is a fault in the analysis, not in the app. Report this diagnostic with its source location.";

const VISITS_REMEDY: &str = " An `outlet` keeps every visit and takes no limit. If the app itself loops over `stack(nav)`, cap it, for example `stack(nav).slice(-20)`.";
const BOUNDED_STATE: &str = " Or declare a bounded list type on the state slot, for example `state items: Item[256] = ...`.";

/// A warning and what `exact verify` needs to list each of its causes once.
pub struct Finding<E = LowerError> {
    /// The warning at its site.
    pub error: E,
    /// What the app evaluates there, such as "derive `count`".
    pub site: String,
    /// Each missing bound that the warning names. Empty when the message says it all.
    pub causes: Vec<Cause>,
}

/// An input that leaves a bound open.
pub struct Cause {
    /// The input as the warnings name it.
    pub input: String,
    /// Whether an edit in the app can set the bound.
    pub editable: bool,
    /// The edits, each a sentence after a space.
    pub advice: Vec<&'static str>,
}

fn cause(plan: &Plan, input: Input, remedies: super::Remedies) -> Cause {
    let mut advice = match input {
        Input::RouteStack => vec![VISITS_REMEDY],
        _ => suggestions(remedies),
    };
    if remedies.contains(Remedy::List) && is_state(&input) {
        advice.push(BOUNDED_STATE);
    }
    Cause {
        input: format_input(plan, input),
        editable: input != Input::RouteStack,
        advice,
    }
}

/// Format diagnostics for an admitted plan that has no source map.
pub fn plan_warnings(plan: &Plan) -> Vec<LowerError> {
    let mut warnings = Vec::new();
    append_for(plan, None, None, &mut warnings);
    warnings
}

/// Place list-step diagnostics on the source of the admitted plan.
pub fn plan_warnings_mapped(plan: &Plan, mapped: &Sites) -> Vec<LowerError> {
    let mut warnings = Vec::new();
    append_for(plan, None, Some(mapped), &mut warnings);
    warnings
}

pub(crate) fn append(
    result: &Result<(Plan, Option<Sites>), Vec<LowerError>>,
    checked: &Checked<'_>,
    warnings: &mut Vec<LowerError>,
) {
    if let Ok((plan, mapped)) = result {
        append_for(plan, Some(checked), mapped.as_ref(), warnings);
    }
}

fn append_for(
    plan: &Plan,
    checked: Option<&Checked<'_>>,
    mapped: Option<&Sites>,
    warnings: &mut Vec<LowerError>,
) {
    let (estimates, mut visits) = Pass::new(plan).run();
    format_for(
        plan,
        (checked, mapped),
        estimates,
        false,
        |_, finding| warnings.push(finding.error),
        &mut visits,
        #[cfg(test)]
        super::tests::Seed::None,
    );
}

pub(super) fn format_for(
    plan: &Plan,
    (checked, mapped): (Option<&Checked<'_>>, Option<&Sites>),
    estimates: Vec<SiteBound>,
    report_rows: bool,
    mut warn: impl FnMut(Site, Finding),
    visits: &mut Visits,
    #[cfg(test)] seed: super::tests::Seed,
) {
    let mut names = Names::default();
    let mut row_findings = HashSet::new();
    let mut step_findings = HashSet::new();
    for estimate in estimates {
        visits.count(1);
        let unbounded_steps = !estimate.holds_for_all_admitted_values();
        let rows = report_rows && unbounded_rows(plan, &estimate);
        #[cfg(test)]
        let rows = rows && !matches!(seed, super::tests::Seed::OmitRenderRows);
        if !unbounded_steps && !rows {
            continue;
        }
        let (site, span) = name(plan, checked, mapped, estimate.site);
        let mut emit = |id, message: String, causes, visits: &mut Visits| {
            visits.count(message.len());
            let finding = Finding {
                error: LowerError { id, span, message },
                site: site.clone(),
                causes,
            };
            warn(estimate.site, finding);
        };
        if unbounded_steps {
            let analysis = match estimate.steps {
                Bound::FromInput(input) => analysis_note(input),
                _ => None,
            };
            let mut incomplete =
                matches!(estimate.steps, Bound::FromInput(Input::AnalysisIncomplete));
            let mut message = match &estimate.steps {
                _ if analysis.is_some() => {
                    format!("{} while checking {site}.", analysis.unwrap())
                }
                Bound::AtMost(u64::MAX) => format!(
                    "The upper bound for {site} exceeds 65,536 list steps."
                ),
                Bound::AtMost(n) => format!(
                    "{site} has an upper bound of {n} list steps in one evaluation. The limit is 65,536."
                ),
                bound => {
                    let (inputs, contains_incomplete) =
                        names.read(plan, bound, visits, #[cfg(test)] seed);
                    incomplete = contains_incomplete;
                    match bound {
                        Bound::FromInput(_) => format!(
                            "{inputs} can change the list-step work in {site}. The compiler cannot establish that it stays within 65,536 steps."
                        ),
                        _ => format!(
                            "Work in {site} depends on these inputs ({inputs}). The compiler cannot establish that it stays within 65,536 steps."
                        ),
                    }
                }
            };
            let limit_edit = match estimate.steps {
                Bound::FromInput(Input::AnalysisSnapshotLimit) => Some(
                    " Evaluate the nested conditional in a local before constructing the expression that holds it",
                ),
                Bound::FromInput(Input::AnalysisCallbackLimit) => {
                    Some(" Move a nested callback into a separate evaluation")
                }
                _ => None,
            };
            if let Some(edit) = limit_edit {
                message.push_str(edit);
                message.push_str(", then rebuild: what the limit hid is reported next.");
            } else if estimate.steps == Bound::FromInput(Input::RouteStack) {
                message.push_str(VISITS_REMEDY);
            } else if analysis.is_none() {
                remedies(&mut message, estimate.remedies);
                if estimate.remedies.contains(Remedy::List)
                    && bound_has_state_input(&estimate.steps)
                {
                    message.push_str(BOUNDED_STATE);
                }
            }
            if incomplete {
                message.push_str(INCOMPLETE_REMEDY);
            }
            if mapped.is_none() || span.line == 0 || step_findings.insert((span, message.clone())) {
                let causes = if report_rows && analysis.is_none() {
                    inputs(&estimate.steps, visits)
                } else {
                    Vec::new()
                };
                let causes = causes
                    .into_iter()
                    .map(|input| cause(plan, input, estimate.remedies))
                    .collect();
                emit("lower-termination-bound", message, causes, visits);
            }
        }
        if rows {
            let inputs = inputs(&estimate.instances, visits);
            if inputs.is_empty() {
                let mut message = format!("The upper bound for instances of {site} exceeds the compiler's counting range.");
                message
                    .push_str(" Cap the current and enclosing loop subjects with `.slice(0, 1)`.");
                if span.line == 0 || row_findings.insert((span, message.clone())) {
                    emit("unbounded-render-rows", message, Vec::new(), visits);
                }
            }
            for input in inputs {
                let name = Names::input(&mut names.inputs, plan, input, visits);
                if span.line != 0 && !row_findings.insert((span, name.to_owned())) {
                    continue;
                }
                let mut message = format!(
                    "The compiler cannot bound the instances of {site} from this input ({name})."
                );
                if input == Input::AnalysisIncomplete {
                    message.push_str(INCOMPLETE_REMEDY);
                } else if input == Input::RouteStack {
                    message.push_str(
                        " Each visit can render a separate row, even when visits share a route.",
                    );
                    message.push_str(VISITS_REMEDY);
                } else if analysis_note(input).is_none() {
                    message.push_str(
                        " Cap the unbounded subjects of this loop and its enclosing loops.",
                    );
                    remedies(&mut message, estimate.row_remedies);
                }
                let causes = match analysis_note(input) {
                    Some(_) => Vec::new(),
                    None => vec![cause(plan, input, estimate.row_remedies)],
                };
                emit("unbounded-render-rows", message, causes, visits);
            }
        }
    }
}

fn inputs(bound: &Bound, visits: &mut Visits) -> Vec<Input> {
    match bound {
        Bound::FromInput(input) => vec![*input],
        Bound::FromInputs(inputs) => inputs.values_counted(visits),
        Bound::AtMost(_) => Vec::new(),
    }
}

fn suggestions(remedies: super::Remedies) -> Vec<&'static str> {
    macro_rules! split {
        ($end:literal) => {
            concat!(" `split` can make a piece of each character, so give its text an end, for example `text.slice(0, ", $end, ").split(separator)`.")
        };
    }
    [
        (
            Remedy::Range,
            " Cap a range count with `range(min(count, 1))`.",
        ),
        (Remedy::Split, split!(1024)),
        (Remedy::Split256, split!(256)),
        (Remedy::Split64, split!(64)),
        (
            Remedy::Flat,
            " Before flattening, cap the outer list and each inner list with `lists.slice(0, 1).map(items => items.slice(0, 1)).flat()`.",
        ),
        (
            Remedy::List,
            " Cap each list before iterating, for example `items.slice(0, 1)`.",
        ),
    ]
    .into_iter()
    .filter(|(remedy, _)| remedies.contains(*remedy))
    .map(|(_, suggestion)| suggestion)
    .collect()
}

fn remedies(message: &mut String, remedies: super::Remedies) {
    let caps = suggestions(remedies);
    if caps.len() > 1 {
        message.push_str(" Apply these caps together.");
    }
    message.extend(caps);
}

fn is_state(input: &Input) -> bool {
    matches!(
        input,
        Input::Slot(_) | Input::CarriedState(_) | Input::PersistedState(_) | Input::LateState(_)
    )
}

fn bound_has_state_input(bound: &Bound) -> bool {
    inputs(bound, &mut Visits::default()).iter().any(is_state)
}

pub(super) fn unbounded_rows(plan: &Plan, estimate: &SiteBound) -> bool {
    matches!(estimate.site, Site::RenderRegion(id) if plan.region(id).kind == RegionKind::Each)
        && !matches!(estimate.instances, Bound::AtMost(n) if n < u64::MAX)
}

#[derive(Default)]
struct Names {
    inputs: HashMap<Input, String>,
    causes: HashMap<usize, (String, bool)>,
}

impl Names {
    fn read(
        &mut self,
        plan: &Plan,
        bound: &Bound,
        visits: &mut Visits,
        #[cfg(test)] seed: super::tests::Seed,
    ) -> (&str, bool) {
        match bound {
            Bound::FromInput(input) => (
                Self::input(&mut self.inputs, plan, *input, visits),
                *input == Input::AnalysisIncomplete,
            ),
            Bound::FromInputs(inputs) => {
                let root = inputs.root();
                #[cfg(test)]
                if matches!(seed, super::tests::Seed::ReformatNames) {
                    self.causes.remove(&root);
                }
                let (names, incomplete) = self.causes.entry(root).or_insert_with(|| {
                    let mut names = String::new();
                    let mut incomplete = false;
                    for input in inputs.values_counted(visits) {
                        if !names.is_empty() {
                            names.push_str(", ");
                        }
                        incomplete |= input == Input::AnalysisIncomplete;
                        names.push_str(Self::input(&mut self.inputs, plan, input, visits));
                    }
                    visits.count(names.len());
                    (names, incomplete)
                });
                (names, *incomplete)
            }
            Bound::AtMost(_) => unreachable!("a numeric bound has no named inputs"),
        }
    }

    fn input<'a>(
        inputs: &'a mut HashMap<Input, String>,
        plan: &Plan,
        input: Input,
        visits: &mut Visits,
    ) -> &'a str {
        inputs.entry(input).or_insert_with(|| {
            let text = format_input(plan, input);
            visits.count(1 + text.len());
            text
        })
    }
}

const ROUTED: &str = "@route_res:";

/// The name without what the compiler adds to tell a component's copies apart.
fn authored(plan: &Plan, name: StrId) -> &str {
    let name = plan.str(name);
    let name = name.strip_prefix(ROUTED).unwrap_or(name);
    name.split('#').next().unwrap_or(name)
}

fn name(
    plan: &Plan,
    checked: Option<&Checked<'_>>,
    mapped: Option<&Sites>,
    site: Site,
) -> (String, Span) {
    let root = checked.map(|c| &c.expanded.root);
    let (name, span) = match site {
        Site::Action(id) => (
            format!("action `{}`", authored(plan, plan.action(id).name)),
            mapped
                .and_then(|m| m.actions.get(id.0 as usize).map(|a| a.span))
                .or_else(|| {
                    root.and_then(|r| r.actions.get(id.0 as usize))
                        .map(|a| a.span)
                }),
        ),
        Site::Derive(id) => (
            format!(
                "{} `{}`",
                // The compiler makes this derive to hold a routed screen's resource.
                match plan.str(plan.derive(id).name).starts_with(ROUTED) {
                    true => "resource",
                    false => "derive",
                },
                authored(plan, plan.derive(id).name)
            ),
            mapped
                .and_then(|m| m.derives.get(id.0 as usize).map(|d| d.span))
                .or_else(|| {
                    root.and_then(|r| r.derives.get(id.0 as usize))
                        .map(|d| d.span)
                }),
        ),
        Site::State(id) => (
            format!(
                "initializer of state `{}`",
                authored(plan, plan.slot(id).name)
            ),
            mapped
                .and_then(|m| m.slots.get(id.0 as usize).map(|s| s.span))
                .or_else(|| {
                    root.and_then(|r| r.states.get(id.0 as usize))
                        .map(|s| s.span)
                }),
        ),
        Site::Handler(node, id) => (
            format!("handler `{}`", plan.handler(id).event.name()),
            mapped.and_then(|m| m.nodes.get(node.0 as usize).map(|n| n.span)),
        ),
        Site::Timer(id) => (
            format!("timer `{}`", authored(plan, plan.timer(id).name)),
            mapped
                .and_then(|m| m.timers.get(id.0 as usize).copied())
                .or_else(|| {
                    root.and_then(|r| r.tasks.get(id.0 as usize))
                        .map(|t| t.span)
                }),
        ),
        Site::Sequence(id) => (
            format!("sequence `{}`", authored(plan, plan.sequence(id).name)),
            mapped
                .and_then(|m| m.sequences.get(id.0 as usize).copied())
                .or_else(|| {
                    root.and_then(|r| r.sequences.get(id.0 as usize))
                        .map(|q| q.span)
                }),
        ),
        Site::Resource(id) => (
            format!("resource `{}`", authored(plan, plan.resource(id).name)),
            mapped
                .and_then(|m| m.resources.get(id.0 as usize).map(|r| r.span))
                .or_else(|| {
                    root.and_then(|r| r.resources.get(id.0 as usize))
                        .map(|r| r.span)
                }),
        ),
        Site::RenderRegion(id) => (
            match plan.region(id).kind {
                RegionKind::Each => "render loop".into(),
                RegionKind::When => "render condition".into(),
                RegionKind::Match => "render match".into(),
            },
            mapped.and_then(|m| m.region_spans.get(id.0 as usize).map(|s| s.0)),
        ),
        Site::RenderNode(id) => (
            "render node".into(),
            mapped.and_then(|m| m.nodes.get(id.0 as usize).map(|n| n.span)),
        ),
    };
    let name = if plan.snapshot_entry.is_empty() {
        name
    } else {
        format!("{name} in entry `{}`", plan.snapshot_entry)
    };
    (
        name,
        span.or_else(|| root.map(|r| r.span)).unwrap_or_default(),
    )
}

fn format_input(plan: &Plan, input: Input) -> String {
    match input {
        Input::Reply(id) => format!("The reply to `{}`", authored(plan, plan.resource(id).name)),
        Input::Mutation(id) => format!(
            "The mutation reply to `{}`",
            authored(plan, plan.mutation(id).name)
        ),
        Input::Slot(id) => format!("State `{}`", authored(plan, plan.slot(id).name)),
        Input::Snapshot(id) => format!("Snapshot input `{}`", authored(plan, plan.slot(id).name)),
        Input::PersistedState(id) => {
            format!("Restored state `{}`", authored(plan, plan.slot(id).name))
        }
        Input::CarriedState(id) => {
            format!("Carried state `{}`", authored(plan, plan.slot(id).name))
        }
        Input::LateState(id) => format!("Late state `{}`", authored(plan, plan.slot(id).name)),
        Input::Locale(id) => format!("The host locale `{}`", authored(plan, plan.slot(id).name)),
        Input::Parameter(id, index) => {
            let row = plan.action(id);
            let action = authored(plan, row.name);
            match row.params.iter().nth(usize::from(index)) {
                Some(param) => format!(
                    "Input `{}` to action `{action}`",
                    plan.str(plan.param(param).name)
                ),
                None => format!("Input {} to action `{action}`", u32::from(index) + 1),
            }
        }
        Input::Route => "The URL or navigation state".into(),
        Input::RouteStack => "The number of retained navigation visits".into(),
        Input::RouteParameter(Some(key)) => format!("The route parameter `{}`", plan.str(key)),
        Input::RouteParameter(None) => "A route parameter".into(),
        Input::Query(Some(key)) => format!("The URL query parameter `{}`", plan.str(key)),
        Input::Query(None) => "The URL query".into(),
        Input::Clock => "The clock".into(),
        Input::Geometry => "The presented view's geometry".into(),
        Input::SharedFiles => "Files shared with the app".into(),
        Input::Row(Some(region)) => format!("The item or index from render region {}", region.0),
        Input::Row(None) => "The enclosing render row's item or index".into(),
        Input::AnalysisSnapshotLimit | Input::AnalysisCallbackLimit | Input::AnalysisIncomplete => {
            analysis_note(input).unwrap().into()
        }
        Input::PlanValue => "A value computed by the plan".into(),
    }
}

fn analysis_note(input: Input) -> Option<&'static str> {
    match input {
        Input::AnalysisSnapshotLimit => {
            Some("The analysis reached its 256-value branch snapshot limit")
        }
        Input::AnalysisCallbackLimit => Some("The analysis reached its callback nesting limit"),
        Input::AnalysisIncomplete => Some("The analysis could not interpret 1 affected body site"),
        _ => None,
    }
}
