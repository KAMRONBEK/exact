use super::{values::Remedy, Bound, Input, Pass, Site, SiteBound, Visits, LIST_STEP_LIMIT};
use crate::{LowerError, Sites};
use contract_syntax::Span;
use contract_types::Checked;
use exact_plan::{bytecode, Code, DerivesId, Opcode, Plan, RegionKind, Stdlib, StrId, TypeKind};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

const INCOMPLETE_REMEDY: &str = " This is a fault in the analysis, not in the app. Report this diagnostic with its source location.";

/// Why an edit of the app cannot limit the visits that an `outlet` draws.
pub const OUTLET_VISITS: &str = " An `outlet` keeps every visit and takes no limit.";
const VISITS_REMEDY: &str =
    " A screen that owns a read needs the whole `stack(nav)`. For a loop that can show fewer visits, cap it, for example `stack(nav).slice(-20)`. The number of pages in `routes` is no limit, because each `push` adds a visit, as when two pages open each other.";
const BOUNDED_STATE: &str = " Or declare a bounded list type on the state slot, for example `state items: Item[256] = ...`.";

/// A warning and what `exact verify` needs to list each of its causes once.
pub struct Finding<E = LowerError> {
    /// The warning at its site.
    pub error: E,
    /// What the app evaluates there, such as "derive `count`".
    pub site: String,
    /// Each missing bound that the warning names. Empty when the message says it all.
    pub causes: Vec<Cause>,
    /// What passing the list-step limit does. `None` for a warning about rows alone.
    pub stop: Option<Stop>,
}

/// What happens to the app when an evaluation passes the list-step limit.
#[derive(Clone)]
pub struct Stop {
    /// The hosts and the consequence, as one sentence.
    pub sentence: String,
    /// About how many rows it takes, where the plan shows it.
    pub rows: Option<u64>,
    /// The list steps of the worst case, where every size has a maximum.
    pub steps: Option<u64>,
    /// The derive whose steps are charged again for each item of a list.
    pub repeated: Option<String>,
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

fn cause(plan: &Plan, input: Input, remedies: super::Remedies, rows: Option<u64>) -> Cause {
    let mut advice = match input {
        Input::RouteStack => vec![OUTLET_VISITS, VISITS_REMEDY],
        _ => suggestions(remedies, rows),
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
    append_for(plan, None, None, &Estimates::default(), &mut warnings);
    warnings
}

/// Place list-step diagnostics on the source of the admitted plan.
pub fn plan_warnings_mapped(plan: &Plan, mapped: &Sites) -> Vec<LowerError> {
    let mut warnings = Vec::new();
    append_for(
        plan,
        None,
        Some(mapped),
        &Estimates::default(),
        &mut warnings,
    );
    warnings
}

/// The list steps of one plan, which are estimated once for all the views they are named from.
#[derive(Default)]
pub(crate) struct Estimates(pub(super) OnceCell<(Vec<SiteBound>, RefCell<Visits>)>);

pub(crate) fn append(
    result: &Result<(Plan, Option<Sites>), Vec<LowerError>>,
    checked: &Checked<'_>,
    estimates: &Estimates,
    warnings: &mut Vec<LowerError>,
) {
    if let Ok((plan, mapped)) = result {
        append_for(plan, Some(checked), mapped.as_ref(), estimates, warnings);
    }
}

fn append_for(
    plan: &Plan,
    checked: Option<&Checked<'_>>,
    mapped: Option<&Sites>,
    estimates: &Estimates,
    warnings: &mut Vec<LowerError>,
) {
    let (estimates, visits) = estimates.0.get_or_init(|| {
        let (estimates, visits) = Pass::new(plan).run();
        (estimates, RefCell::new(visits))
    });
    format_for(
        plan,
        (checked, mapped),
        estimates.clone(),
        false,
        |_, finding| warnings.push(finding.error),
        &mut visits.borrow_mut(),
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
    let mut derives = HashMap::new();
    for estimate in &estimates {
        if let (Site::Derive(id) | Site::Argument(_, id), Bound::AtMost(n)) =
            (estimate.site, &estimate.steps)
        {
            let most = derives.entry(id).or_insert(0);
            *most = (*n).max(*most);
        }
    }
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
        let mut emit = |id, message: String, causes, stop, visits: &mut Visits| {
            visits.count(message.len());
            let finding = Finding {
                error: LowerError { id, span, message },
                site: site.clone(),
                causes,
                stop,
            };
            warn(estimate.site, finding);
        };
        if unbounded_steps {
            // A place in the view has no name of its own.
            let site = match estimate.site {
                Site::RenderRegion(_) | Site::RenderNode(_) => format!("this {site}"),
                _ => site.clone(),
            };
            let analysis = match estimate.steps {
                Bound::FromInput(input) => analysis_note(input),
                _ => None,
            };
            let mut sources: &[Input] = &[];
            let mut message = match &estimate.steps {
                _ if analysis.is_some() => {
                    format!("{} while checking {site}.", analysis.unwrap())
                }
                Bound::AtMost(u64::MAX) => format!(
                    " In the worst case {site} takes more list steps than the compiler can count. The limit is 65,536."
                ),
                Bound::AtMost(n) => format!(
                    " In the worst case {site} takes {} list steps. The limit is 65,536.",
                    grouped(*n)
                ),
                bound => {
                    let (inputs, values) =
                        names.read(plan, bound, visits, #[cfg(test)] seed);
                    sources = values;
                    match bound {
                        Bound::FromInput(_) => format!(
                            " {inputs} has no limit, and {site} can take at most 65,536 list steps."
                        ),
                        _ => format!(
                            " These inputs have no limit ({inputs}), and {site} can take at most 65,536 list steps."
                        ),
                    }
                }
            };
            let stop = analysis.is_none().then(|| stop(plan, &estimate, sources));
            if let Some(stop) = &stop {
                message.insert_str(0, &stop.sentence);
                if let Some(derive) = &stop.repeated {
                    message.push_str(&repeated_note(derive));
                } else if let Some(steps) = stop.steps {
                    message.push_str(&reread_note(plan, estimate.site, steps, &derives));
                }
            }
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
                message.push_str(OUTLET_VISITS);
                message.push_str(VISITS_REMEDY);
            } else if analysis.is_none() {
                remedies(&mut message, estimate.remedies, estimate.rows);
                if estimate.remedies.contains(Remedy::List) && sources.iter().any(is_state) {
                    message.push_str(BOUNDED_STATE);
                }
            }
            if matches!(estimate.steps, Bound::FromInput(Input::AnalysisIncomplete))
                || sources.contains(&Input::AnalysisIncomplete)
            {
                message.push_str(INCOMPLETE_REMEDY);
            }
            if mapped.is_none() || span.line == 0 || step_findings.insert((span, message.clone())) {
                let causes = if report_rows { sources } else { &[] };
                let causes = causes
                    .iter()
                    .map(|&input| cause(plan, input, estimate.remedies, estimate.rows))
                    .collect();
                emit("lower-termination-bound", message, causes, stop, visits);
            }
        }
        if rows {
            let inputs = inputs(&estimate.instances, visits);
            if inputs.is_empty() {
                let mut message = format!("The upper bound for instances of {site} exceeds the compiler's counting range.");
                message
                    .push_str(" Cap the current and enclosing loop subjects with `.slice(0, 1)`.");
                if span.line == 0 || row_findings.insert((span, message.clone())) {
                    emit("unbounded-render-rows", message, Vec::new(), None, visits);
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
                    message.push_str(OUTLET_VISITS);
                    message.push_str(VISITS_REMEDY);
                } else if analysis_note(input).is_none() {
                    message.push_str(
                        " Cap the unbounded subjects of this loop and its enclosing loops.",
                    );
                    remedies(&mut message, estimate.row_remedies, None);
                }
                let causes = match analysis_note(input) {
                    Some(_) => Vec::new(),
                    None => vec![cause(plan, input, estimate.row_remedies, None)],
                };
                emit("unbounded-render-rows", message, causes, None, visits);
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

/// What the hosts do once `estimate` passes the limit, and when that is.
fn stop(plan: &Plan, estimate: &SiteBound, sources: &[Input]) -> Stop {
    let rows = estimate.rows.map(about);
    let when = match (&estimate.steps, rows) {
        (Bound::AtMost(_), _) => String::new(),
        (_, rows) => rows
            .and_then(|rows| at_rows(plan, sources, rows))
            .unwrap_or_else(|| " once a list is long enough".into()),
    };
    let result = match estimate.site {
        Site::Action(_) | Site::Handler(..) => "an action can stop and undo its changes",
        Site::State(_) => "the page can fail to open",
        Site::RenderNode(_) => "the page can stop updating or show nothing here",
        _ => "the page can stop updating",
    };
    let sentence = if web_counts(plan, estimate.site) {
        format!("On every platform {result}{when}.")
    } else {
        format!("On iOS, macOS, Android, Linux and Windows {result}{when}; a published web page only gets slow.")
    };
    Stop {
        sentence,
        rows,
        steps: match estimate.steps {
            Bound::AtMost(n) => Some(n),
            _ => None,
        },
        repeated: estimate.repeated.map(|id| called(plan, id)),
    }
}

/// A web page counts the steps of an action that joins lists. With a paged resource it also
/// counts those of requests and root derives.
fn web_counts(plan: &Plan, site: Site) -> bool {
    let joins = |body: Code| {
        bytecode::instructions(plan.code(body)).any(|step| {
            step.is_ok_and(|s| s.op == Opcode::Call && s.args[0] == Stdlib::Concat as u64)
        })
    };
    match site {
        Site::Action(id) => joins(plan.action(id).body),
        Site::Derive(id) => !plan.resource_pages.is_empty() && plan.derive(id).owner.is_none(),
        Site::Resource(_) => !plan.resource_pages.is_empty(),
        _ => false,
    }
}

/// Two leading digits of `n`, since the count is an estimate.
fn about(n: u64) -> u64 {
    let unit = 10u64.pow(n.max(1).ilog10().saturating_sub(1));
    n / unit * unit
}

/// `n` with a comma between each three digits.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn at_rows(plan: &Plan, inputs: &[Input], rows: u64) -> Option<String> {
    let named = |input: &Input| {
        let (name, ty) = match *input {
            Input::Reply(id) => (plan.resource(id).name, plan.resource(id).ty),
            Input::Mutation(id) => (plan.mutation(id).name, plan.mutation(id).ty),
            Input::Slot(id)
            | Input::Snapshot(id)
            | Input::PersistedState(id)
            | Input::CarriedState(id)
            | Input::LateState(id) => (plan.slot(id).name, plan.slot(id).ty),
            Input::Parameter(id, index) => {
                let param = plan.action(id).params.iter().nth(usize::from(index))?;
                (plan.param(param).name, plan.param(param).ty)
            }
            _ => return None,
        };
        let name = authored(plan, name);
        (!name.starts_with('@')).then(|| (format!("`{name}`"), plan.type_(ty).kind))
    };
    let named = inputs.iter().map(named).collect::<Option<Vec<_>>>()?;
    let count = format!("{} row{}", grouped(rows), if rows == 1 { "" } else { "s" });
    Some(match &named[..] {
        [(name, TypeKind::List)] => format!(" at about {count} of {name}"),
        [(name, _)] => format!(" once a list in {name} has about {count}"),
        [first @ .., (last, _)] => {
            let first: Vec<_> = first.iter().map(|(name, _)| name.as_str()).collect();
            format!(
                " once {} and {last} have about {count} each",
                first.join(", ")
            )
        }
        [] => return None,
    })
}

fn repeated_note(derive: &str) -> String {
    let (first, rest) = derive.split_at(1);
    let first = first.to_uppercase();
    format!(" {first}{rest} is charged again for each item, because it is read inside a function that runs for each item, such as the one in `items.filter(…)`. Pass its value as an argument of a `fn` that does the filtering, so that it is charged once.")
}

/// The derives that one evaluation of `site` always reads more than once, where the readings
/// after the first take at least half of its `steps` or put it over the limit. An evaluation
/// keeps a component's derive after the first reading, and still charges every reading in full.
fn reread_note(plan: &Plan, site: Site, steps: u64, derives: &HashMap<DerivesId, u64>) -> String {
    let bodies: Vec<Code> = match site {
        Site::Derive(id) => vec![plan.derive(id).body],
        Site::Action(id) => vec![plan.action(id).body],
        Site::RenderNode(id) => (plan.node(id).bindings.iter())
            .map(|binding| plan.binding(binding).expr)
            .collect(),
        _ => Vec::new(),
    };
    let again = |body: Code| {
        let (mut reads, mut branch) = (BTreeMap::new(), 0);
        for step in bytecode::instructions(plan.code(body)).flatten() {
            match step.op {
                // The steps up to the target run for some values or items only.
                Opcode::Jump
                | Opcode::JumpIfFalse
                | Opcode::JumpIfNone
                | Opcode::Map
                | Opcode::Filter => branch = branch.max(step.args[0] as usize),
                Opcode::LoadDerive if step.pc >= branch => {
                    let id = DerivesId(step.args[0] as u32);
                    // A `match` reads its subject under a name of the compiler's.
                    let ours = plan.str(plan.derive(id).name).starts_with("__match");
                    if plan.derive(id).unsettled && !ours {
                        *reads.entry(id.0).or_insert(0) += 1;
                    }
                }
                _ => {}
            }
        }
        let costs = reads.into_iter().filter_map(|(id, times)| {
            let cost = derives.get(&DerivesId(id)).filter(|cost| **cost > 0)?;
            (times > 1).then(|| (id, times, cost.saturating_mul(times - 1)))
        });
        costs.collect::<Vec<_>>()
    };
    let total = |reads: &Vec<(u32, u64, u64)>| -> u64 { reads.iter().map(|r| r.2).sum() };
    let Some(reads) = bodies.into_iter().map(again).max_by_key(total) else {
        return String::new();
    };
    let saved = total(&reads);
    if saved == 0 || saved < steps / 2 && steps.saturating_sub(saved) > LIST_STEP_LIMIT {
        return String::new();
    }
    let read = |(id, times, _): &(u32, u64, u64)| {
        format!("{} {times} times", called(plan, DerivesId(*id)))
    };
    let names: Vec<_> = reads.iter().map(read).collect();
    format!(" It reads {}, and each reading is charged in full. Pass each value once, as an argument of a `fn` that does the rest.", names.join(" and "))
}

fn suggestions(remedies: super::Remedies, rows: Option<u64>) -> Vec<&'static str> {
    macro_rules! split {
        ($end:literal) => {
            concat!(" `split` and `graphemes` can make a piece of each character, so give the text an end, for example `text.slice(0, ", $end, ").split(separator)`.")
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
            match rows {
                Some(0..30) => " Cap each list before iterating, for example `items.slice(0, 10)`.",
                Some(30..100) => {
                    " Cap each list before iterating, for example `items.slice(0, 30)`."
                }
                _ => " Cap each list before iterating, for example `items.slice(0, 100)`.",
            },
        ),
    ]
    .into_iter()
    .filter(|(remedy, _)| remedies.contains(*remedy))
    .map(|(_, suggestion)| suggestion)
    .collect()
}

fn remedies(message: &mut String, remedies: super::Remedies, rows: Option<u64>) {
    let caps = suggestions(remedies, rows);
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

pub(super) fn unbounded_rows(plan: &Plan, estimate: &SiteBound) -> bool {
    matches!(estimate.site, Site::RenderRegion(id) if plan.region(id).kind == RegionKind::Each)
        && !matches!(estimate.instances, Bound::AtMost(n) if n < u64::MAX)
}

#[derive(Default)]
struct Names {
    inputs: HashMap<Input, String>,
    causes: HashMap<usize, (String, Vec<Input>)>,
}

impl Names {
    fn read<'a>(
        &'a mut self,
        plan: &Plan,
        bound: &'a Bound,
        visits: &mut Visits,
        #[cfg(test)] seed: super::tests::Seed,
    ) -> (&'a str, &'a [Input]) {
        match bound {
            Bound::FromInput(input) => (
                Self::input(&mut self.inputs, plan, *input, visits),
                std::slice::from_ref(input),
            ),
            Bound::FromInputs(inputs) => {
                let root = inputs.root();
                #[cfg(test)]
                if matches!(seed, super::tests::Seed::ReformatNames) {
                    self.causes.remove(&root);
                }
                let (names, values) = self.causes.entry(root).or_insert_with(|| {
                    let mut names = String::new();
                    let values = inputs.values_counted(visits);
                    for &input in &values {
                        if !names.is_empty() {
                            names.push_str(", ");
                        }
                        names.push_str(Self::input(&mut self.inputs, plan, input, visits));
                    }
                    visits.count(names.len());
                    (names, values)
                });
                (names, values)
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
    let end = name.find('#').or(name.rfind("@c").filter(|at| *at > 0));
    &name[..end.unwrap_or(name.len())]
}

/// A derive as the author knows it. The compiler makes derives to hold a routed screen's
/// resource and a component's argument.
fn called(plan: &Plan, derive: DerivesId) -> String {
    let id = plan.derive(derive).name;
    let name = authored(plan, id);
    let bound = name.strip_prefix("__let_").or(name.strip_prefix("__arm_"));
    if let Some(name) = bound {
        return format!("`{name}`");
    }
    match name.strip_prefix("@argument:") {
        Some(name) => format!("argument `{name}`"),
        // A component that is compiled once is before the name: `Card::title`.
        None if plan.component_prop(derive.0).is_some() => {
            format!("argument `{}`", name.rsplit("::").next().unwrap_or(name))
        }
        None if plan.str(id).starts_with(ROUTED) => format!("resource `{name}`"),
        None => format!("derive `{name}`"),
    }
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
        Site::Argument(at, id) => (
            called(plan, id),
            mapped.and_then(|m| {
                let used = m.component_uses.iter().find(|u| u.1 == at).map(|u| u.0);
                used.or_else(|| Some(m.derives.get(id.0 as usize)?.span))
            }),
        ),
        Site::Derive(id) => (
            called(plan, id),
            mapped
                .and_then(|m| {
                    let derive = m.derives.get(id.0 as usize)?;
                    // An argument is written where the component is used.
                    let passed = derive.name.starts_with("@argument:");
                    let used = passed.then(|| m.instances.get(derive.instance as usize));
                    Some(used.flatten().map_or(derive.span, |used| used.call))
                })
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
                // The compiler passes what a nested action reads around it.
                Some(param) if plan.str(plan.param(param).name).starts_with("@capture") => {
                    format!("A value that action `{action}` reads")
                }
                Some(param) => format!(
                    "Input `{}` to action `{action}`",
                    authored(plan, plan.param(param).name)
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
