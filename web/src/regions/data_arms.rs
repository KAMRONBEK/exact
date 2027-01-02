//! A route module holds the views only that route can draw. Routes that share a
//! large view load one additional module on first use (LLP 1191 D2.3).
//! A moved arm reads the shared library through `$a`. Its stub draws through
//! the module once the loader has installed it.
//!
//! A missing view rolls its turn back until the module arrives. A session with blur
//! handlers keeps separate retries for an arrived entry and a competing action.
//! A new visit retires both. If the field's module fails to load, the
//! browser still owns the arrival, so the turn follows it without the field edit.
//! An ordinary action stays refused until a new attempt (LLP 1177.022 I1).
//! If the browser has already moved to the address, a failed fetch goes back to the visit that
//! the page shows. If the server answers without the file, a new release has replaced it, and
//! the page loads the document of the address (`view-failed.js`). A turn that ran before the
//! server answered can hold newer state, and then the page stays.
//! A document that a guard refuses is empty by then. It opens the page that the guard names as a
//! document of its own.
//! A document loads its own routes before activation.
//! A change of login does not wait for a view: the old login's page and requests end at once. The
//! page then draws without the view (`turn.bare`) until it arrives, and tries a failed fetch
//! again each second (`view-late.js`).
use super::data_library::{splice, through};
use super::derive_tables::join;
use super::kept::Kept;
use crate::control_emission::{choose, pick};
use crate::output_measure::in_parallel;
use crate::{census::Census, plan::Plan};
use exact_plan::{Opcode as O, RegionKind, Stdlib, StrId};
use std::collections::{BTreeMap, BTreeSet};

/// A route module's handle on the library.
const ARMS: &str = "$a";
/// How a route module that holds its view exports it.
pub(super) const ARM_EXPORT: &str = "export function regionArm($a){";
/// The least view code worth a fetch of its own.
pub(super) const ARM_BYTES: usize = 1_024;
const HEAD: &str = "function regionLibrary($c){";
/// The library among the scripts that a session keeps. No route has such a name.
const LIBRARY: &str = "$library";
/// The names the moved views add to the library and read from the runtime module.
const NAMES: [&str; 16] = [
    "regionTurn",
    "regionWait",
    "regionArm",
    "regionArms",
    "regionScope",
    "regionVisit",
    "regionEntry",
    "regionLoaded",
    "regionModule",
    "regionShown",
    "regionTurns",
    "regionSeen",
    "regionFailed",
    "regionFills",
    "regionLate",
    "regionFill",
];

pub(super) const GROUP: &str = "$group:";

/// Whether the page keeps what waits for a view in `turn.waits` (`blur-retry.js`), which needs the
/// router's `split-blur` hooks. `departs` says that a field can write as the person leaves it.
pub(crate) fn holds_waits(plan: &Plan, departs: bool) -> bool {
    departs || !plan.route_guards.is_empty() || crate::admission::auth::declared(plan)
}

/// Direct comparisons need no evaluation. A stack row must refer to the entry
/// at its own lexical depth, even inside the implicit not-found conditional.
fn direct<'p>(plan: &'p Plan, id: usize) -> Option<&'p str> {
    let row = &plan.regions[id];
    let test = crate::plan::guard_ops(plan, row.subject)?;
    if let Some(name) = super::guarded_name(plan, &test) {
        return Some(name);
    }
    let [entry @ .., (O::Str, name), (O::Eq, _), (O::Return, _)] = test.as_slice() else {
        return None;
    };
    let name = plan.str(StrId(*name as u32));
    #[cfg(test)]
    if plan.facts.publication_work.any_route_test {
        return Some(name);
    }
    let router =
        |code, f: Stdlib| crate::route_scroll::router_projection(plan, code, O::Call, f as u64);
    if let [(O::LoadDerive, id), (O::Field, 1)] = entry {
        let d = &plan.derives[*id as usize];
        return (d.owner.is_none() && router(d.body, Stdlib::Top)).then_some(name);
    }
    let [(O::LoadItem, depth), (O::Field, 1)] = entry else {
        return None;
    };
    #[cfg(test)]
    if plan.facts.publication_work.item_frame_zero && *depth != 0 {
        return None;
    }
    let arm = row.arm?;
    stack_entry(plan, arm, *depth).then_some(name)
}

/// Whether the row `depth` frames out from `arm` is a visit on the router's stack.
fn stack_entry(plan: &Plan, arm: exact_plan::ArmsId, depth: u64) -> bool {
    let Some(each) = crate::expr::Scope::at_arm(plan, arm).frame_region(depth) else {
        return false;
    };
    let row = plan.region(each);
    let stack = Stdlib::Stack as u64;
    row.kind == RegionKind::Each
        && (crate::route_scroll::router_projection(plan, row.subject, O::Call, stack)
            || crate::route_scroll::entry_tabs(plan, each).is_some())
}

/// Whether what a region shows can depend on which route is open. Every read of the router and
/// of a visit counts, also through a derive or what the callers of a component pass, except those
/// that cannot tell routes apart: the plain loops over the stack and the tabs, the length of the
/// stack, and a visit's number, fragment and search parameters. A form that this does not know
/// therefore counts. A state counts by its first value. What a resource replies is data, whatever
/// its request reads.
pub(crate) fn reads_route(plan: &Plan, id: usize) -> bool {
    subject_reads_route(plan, id, false)
}

fn subject_reads_route(plan: &Plan, id: usize, argument: bool) -> bool {
    let row = &plan.regions[id];
    let each = exact_plan::RegionsId(id as u32);
    let plain = crate::route_scroll::router_tabs(plan, each)
        || crate::route_scroll::entry_tabs(plan, each).is_some();
    !plain
        && route_read(
            plan,
            (row.arm, row.subject),
            [None; 3],
            argument,
            &mut BTreeSet::new(),
        )
}

type Scoped = (Option<exact_plan::ArmsId>, exact_plan::Code);
type Step = Option<(O, u64)>;

/// `after` holds the instructions that take the code's result. `argument` says that a call passes
/// the code to a component, whose view can stand outside the loops around the call.
fn route_read(
    plan: &Plan,
    at: Scoped,
    after: [Step; 3],
    argument: bool,
    seen: &mut BTreeSet<String>,
) -> bool {
    // A derive can be read in more than one way.
    if !seen.insert(format!("{at:?}{after:?}{argument}")) {
        return false;
    }
    let ops: Vec<_> = exact_plan::bytecode::instructions(plan.code(at.1))
        .map(Result::unwrap)
        .collect();
    let router = plan.router.map(|id| u64::from(id.0));
    let is = |step: Step, f: Stdlib| step == Some((O::Call, f as u64));
    let anonymous = |visit: [Step; 2]| {
        matches!(visit[0], Some((O::Field, 0 | 5)))
            || is(visit[0], Stdlib::Fragment)
            || matches!(visit[0], Some((O::Str, _))) && is(visit[1], Stdlib::SearchParam)
    };
    ops.iter().enumerate().any(|(i, op)| {
        let rest = ops[i + 1..].iter().take_while(|op| op.op != O::Return);
        let mut rest = rest.map(|op| Some((op.op, op.args[0]))).chain(after);
        let next: [Step; 3] = std::array::from_fn(|_| rest.next().flatten());
        match op.op {
            O::LoadSlot if Some(op.args[0]) == router => {
                !(is(next[0], Stdlib::Top) && anonymous([next[1], next[2]])
                    || is(next[0], Stdlib::Depth)
                    || is(next[0], Stdlib::Stack) && is(next[1], Stdlib::Length))
            }
            // A state starts from the page that opened, so its first value can name the route.
            O::LoadSlot => {
                let slot = &plan.slots[op.args[0] as usize];
                route_read(plan, (slot.owner, slot.init), next, argument, seen)
            }
            O::LoadItem | O::LoadBound => {
                let scope = at.0.map(|arm| crate::expr::Scope::at_arm(plan, arm));
                let from = scope.and_then(|scope| scope.frame_region(op.args[0]));
                from.is_some_and(|from| {
                    crate::route_scroll::router_tabs(plan, from)
                        || match crate::route_scroll::entry_tabs(plan, from) {
                            Some(_) => !anonymous([next[0], next[1]]),
                            None => argument && binds_routes(plan, from),
                        }
                })
            }
            O::LoadDerive => {
                let derive = &plan.derives[op.args[0] as usize];
                let mut codes = passed(plan, op.args[0] as u32);
                let argument = argument || !codes.is_empty();
                if codes.is_empty() {
                    codes.push((derive.owner, derive.body));
                }
                let mut codes = codes.into_iter();
                codes.any(|at| route_read(plan, at, next, argument, seen))
            }
            _ => false,
        }
    })
}

/// Whether a loop or a match binds what the router holds, as over `stack(nav).map(e => e.name)`.
/// A resource's reply is data, also where the route chooses among its rows.
fn binds_routes(plan: &Plan, from: exact_plan::RegionsId) -> bool {
    let subject = vec![plan.region(from).subject];
    subject_reads_route(plan, from.0 as usize, true)
        && !plan.any_instruction(subject, |op| op.op == O::LoadResource)
}

/// What each call of a component passes for the parameter `derive`, and the arm it stands in.
fn passed(plan: &Plan, derive: u32) -> Vec<Scoped> {
    let Some((def, index)) = plan.component_prop(derive) else {
        return Vec::new();
    };
    let calls = plan.component_uses.iter().filter(|site| site.def == def);
    calls
        .filter_map(|site| {
            let arg = site.args.iter().nth(index as usize)?;
            Some((plan.caller_arm(site), plan.arg(arg).expr))
        })
        .collect()
}

#[derive(Clone, Default)]
pub(crate) struct RouteTargets {
    direct: BTreeMap<usize, String>,
    possible: BTreeMap<usize, BTreeSet<String>>,
    seen: BTreeSet<String>,
}

impl RouteTargets {
    pub(crate) fn contains(&self, id: usize) -> bool {
        self.direct.contains_key(&id) || self.possible.contains_key(&id)
    }

    /// Whether any conditional tests a route's name, so that a route can have a view of its own.
    pub(crate) fn any(plan: &Plan) -> bool {
        (0..plan.regions.len()).any(|id| Self::candidate(plan, id))
    }

    pub(crate) fn candidate(plan: &Plan, id: usize) -> bool {
        let row = &plan.regions[id];
        row.kind == RegionKind::When
            && (direct(plan, id).is_some()
                || super::route_name_guard(plan, row.subject, true).is_some())
    }

    /// Only a false result independent of changing inputs rules out a route.
    /// Use the snapshot's tracked reads so a short-circuited state read in
    /// `isTool && open` leaves a proof on every non-tool route.
    pub(crate) fn observe(&mut self, plan: &Plan, runner: &exact_core_engine::DevStyleSnapshot) {
        let Ok(name) = super::route_name(runner) else {
            return;
        };
        if self.seen.is_empty() {
            let names: BTreeSet<String> = plan
                .routes
                .iter()
                .map(|r| plan.str(r.name).into())
                .collect();
            for (id, row) in plan.regions.iter().enumerate() {
                if row.kind != RegionKind::When {
                    continue;
                }
                if let Some(route) = direct(plan, id) {
                    if names.contains(route) {
                        self.direct.insert(id, route.into());
                    }
                } else if super::route_name_guard(plan, row.subject, true).is_some() {
                    let mut possible = names.clone();
                    // The one document of a client shell opens no other route to observe.
                    if plan.facts.route_options.client_shell {
                        possible.retain(|name| super::can_pass(plan, row.subject, name));
                    }
                    self.possible.insert(id, possible);
                }
            }
        }
        if !self.seen.insert(name.clone()) {
            return;
        }
        for (&id, routes) in &mut self.possible {
            if super::false_reads(plan, runner, plan.regions[id].subject, false)
                .is_some_and(|slots| slots.is_empty())
            {
                routes.remove(&name);
            }
        }
    }

    /// The arm of each conditional that a route's name rules in, once every route is observed.
    pub(crate) fn excluded<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (u32, usize)> + 'a {
        let direct = self.direct.iter();
        let direct = direct.map(move |(&id, route)| (id as u32, usize::from(route != name)));
        let possible = self.possible.iter();
        let possible = possible.filter(move |(_, routes)| !routes.contains(name));
        direct.chain(possible.map(|(&id, _)| (id as u32, 1)))
    }

    pub(super) fn target(&self, id: usize, total: usize) -> Option<String> {
        if let Some(route) = self.direct.get(&id) {
            return Some(route.clone());
        }
        let routes = self.possible.get(&id)?;
        match routes.len() {
            0 => None,
            1 => routes.first().cloned(),
            n if n * 2 <= total => Some(format!(
                "{GROUP}{}",
                routes.iter().cloned().collect::<Vec<_>>().join("+")
            )),
            _ => None,
        }
    }
}

/// The statements reachable from `from`, entering no statement `stop` refuses after the first.
fn reach(
    edges: &[BTreeSet<usize>],
    from: &[usize],
    stop: impl Fn(usize) -> bool,
) -> BTreeSet<usize> {
    let (mut seen, mut pending): (BTreeSet<usize>, Vec<usize>) = (BTreeSet::new(), from.to_vec());
    while let Some(at) = pending.pop() {
        if !seen.insert(at) {
            continue;
        }
        pending.extend(edges[at].iter().filter(|&&to| !stop(to)));
    }
    seen
}

/// Whether `source` parses as a module.
pub(super) fn parses(source: &str) -> Result<(), String> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::mjs()).parse();
    match parsed.diagnostics.first() {
        Some(error) => Err(format!("A data split module does not parse: {error:?}")),
        None => Ok(()),
    }
}

/// What `split` moves for one route.
struct View {
    text: String,
    /// The names that it reads of the library, and whether it writes them.
    reads: BTreeMap<String, bool>,
    own: BTreeSet<usize>,
}

/// Moves each route's view into its module, given each routed module by route name and the
/// conditionals the view emitted that select a route, and returns the library that remains.
/// Nothing moves when the library declares no `turn` to refuse with, or binds a name the move
/// needs.
pub(super) fn split(
    library: &str,
    modules: &BTreeMap<&str, String>,
    views: &mut BTreeMap<String, String>,
    plan: &Plan,
    census: &Census,
    mut kept: Option<&mut Kept>,
) -> Result<Option<String>, String> {
    let body = library
        .strip_prefix(HEAD)
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or("The shared library does not open as one function")?;
    let module = format!("export default function($c){{{body}}}");
    let mut a = Kept::read(kept.as_deref_mut(), LIBRARY, &module)?;
    for entry in a.statements.iter_mut().filter(|s| s.table.is_some()) {
        entry.settle();
    }
    let a = a;
    let turn = a
        .statements
        .iter()
        .position(|s| s.hoisted && s.names == ["turn"]);
    let Some(turn) = turn.filter(|_| {
        !a.bound["turn"].uses.iter().any(|u| u.write)
            && a.statements.iter().any(|s| s.names == ["routeTop"])
            && !NAMES.iter().chain([&ARMS]).any(|n| a.takes(n))
    }) else {
        return Ok(None);
    };
    let declares: BTreeMap<_, _> = a.declarations().collect();
    let references = a.references();
    let mut edges: Vec<BTreeSet<_>> = references
        .iter()
        .map(|uses| {
            uses.iter()
                .filter_map(|(n, _)| declares.get(n).copied())
                .collect()
        })
        .collect();
    for (edges, s) in edges.iter_mut().zip(&a.statements) {
        edges.extend(s.numbered.iter().filter_map(|n| declares.get(n.as_str())));
    }
    // Move a function only when every call selects the same route set.
    let mut sites = BTreeMap::<&str, Vec<String>>::new();
    for (pair, _) in &a.dispatches {
        if let Some(&id) = census.route_selectors.get(pair) {
            if let Some(route) = census.route_targets.target(id, plan.routes.len()) {
                sites.entry(&pair.1).or_default().push(route);
            }
        }
    }
    let mut roots = BTreeMap::<&str, Vec<usize>>::new();
    for (callee, uses) in &sites {
        let route = uses[0].as_str();
        let members = route.strip_prefix(GROUP).unwrap_or(route);
        let Some(&at) = declares.get(callee) else {
            continue;
        };
        // Each dispatch is a distinct reference bound in the library's scope.
        if uses.len() == a.bound[*callee].uses.len()
            && uses.iter().all(|r| r == route)
            && a.statements[at].hoisted
            && at != turn
            && (plan.facts.route_options.client_shell
                || members.split('+').all(|name| modules.contains_key(name)))
        {
            #[cfg(test)]
            if census.publication_work.keep_data_views
                || census.publication_work.one_data_arm && roots.contains_key(route)
            {
                continue;
            }
            roots.entry(route).or_default().push(at);
        }
    }
    let arms: BTreeSet<usize> = roots.values().flatten().copied().collect();
    let entries: Vec<usize> = (0..a.statements.len())
        .filter(|&i| a.statements[i].names.is_empty())
        .collect();
    let base = reach(&edges, &entries, |i| arms.contains(&i));
    let reached: BTreeMap<&str, BTreeSet<usize>> = roots
        .iter()
        .map(|(route, at)| (*route, reach(&edges, at, |i| arms.contains(&i))))
        .collect();
    // How many route sets reach each statement.
    let mut readers = vec![0; a.statements.len()];
    for &at in reached.values().flatten() {
        readers[at] += 1;
    }
    let (mut moved, mut stubs, mut context) = (BTreeSet::new(), BTreeMap::new(), BTreeMap::new());
    let separate = &plan.facts.route_options.separate;
    let parsed = kept.as_mut().map(|kept| std::mem::take(&mut kept.views));
    let parsed = parsed.unwrap_or_default();
    // The view of a route with what it reads of the library and the statements that it takes.
    let view = |route: &str, at: &[usize]| -> Result<Option<View>, String> {
        let own: BTreeSet<usize> = reached[route]
            .iter()
            .copied()
            .filter(|i| !base.contains(i) && readers[*i] == 1)
            .filter(|&i| a.statements[i].hoisted || !a.statements[i].live)
            .collect();
        let bytes: usize = own.iter().map(|&i| a.statements[i].bytes()).sum();
        let minimum = if route.starts_with(GROUP) {
            32 * 1024
        } else if separate.iter().any(|r| r == route) {
            0
        } else {
            ARM_BYTES
        };
        if bytes < minimum {
            return Ok(None);
        }
        let mut reads = BTreeMap::new();
        let mut texts = Vec::with_capacity(own.len());
        for &i in &own {
            let s = &a.statements[i];
            let mut points = vec![];
            for &(name, u) in &references[i] {
                if declares.get(name).is_some_and(|d| own.contains(d)) {
                    continue;
                }
                if u.destructures {
                    return Ok(None);
                }
                *reads.entry(name.to_owned()).or_insert(false) |= u.write;
                points.extend(through(ARMS, name, u));
            }
            texts.push((i, splice(&a.source, s.start..s.end, &points, &[])));
        }
        let entry = |i: usize| a.statements[i].table.is_some();
        let entries = texts.iter().filter(|(i, _)| entry(*i));
        let tables = join(entries.map(|(i, text)| (*i, text.as_str())))?;
        let mut text = ARM_EXPORT.to_owned();
        for (i, own) in &texts {
            text.push_str(match entry(*i) {
                true => tables.get(i).map_or("", String::as_str),
                false => own,
            });
            if !text.ends_with([';', '}']) {
                text.push(';');
            }
        }
        let names: Vec<&str> = at
            .iter()
            .map(|&i| a.statements[i].names[0].as_str())
            .collect();
        text.push_str(&format!("return{{{}}}}}", names.join(",")));
        if parsed.get(route) != Some(&text) {
            parses(&text)?;
        }
        Ok(Some(View { text, reads, own }))
    };
    // An app with many routes waits for this at each save, and no view depends on another.
    let work: Vec<_> = roots.iter().collect();
    let size = |(route, _): &(_, _)| reached[*route].len();
    let results = in_parallel(&work, &census.jobs, size, |(route, at)| view(route, at));
    for ((route, at), result) in work.into_iter().zip(results) {
        let Some(View { text, reads, own }) = result? else {
            continue;
        };
        views.insert((*route).into(), text);
        for (name, written) in reads {
            *context.entry(name).or_insert(false) |= written;
        }
        moved.extend(own);
        stubs.extend(at.iter().map(|&i| (i, *route)));
    }
    if stubs.is_empty() {
        return Ok(None);
    }
    let blur = declares.contains_key("routeBlur");
    let login = crate::admission::auth::declared(plan)
        || !plan.route_guards.is_empty() && crate::web_persist::fences(plan);
    let fades = plan.facts.route_options.page_fade;
    let fields = a.context_fields(&declares, &context);
    let mut out = if plan.facts.route_options.client_shell {
        "function regionLibrary(regionModule,$c){".to_owned()
    } else {
        HEAD.to_owned()
    };
    let entries = a.statements.iter().enumerate();
    let entries = entries.filter(|(i, s)| s.table.is_some() && !moved.contains(i));
    let tables = join(entries.map(|(i, s)| (i, a.text(s))))?;
    for (i, s) in a.statements.iter().enumerate() {
        if let Some(route) = stubs.get(&i) {
            out.push_str(&format!(
                "function {0}(...a){{return regionArm({1}){2}.{0}(...a){3}}}",
                s.names[0],
                crate::resource::quote(route),
                pick(login, "?"),
                pick(login, "??[]"),
            ));
            continue;
        }
        if moved.contains(&i) {
            continue;
        }
        if s.table.is_some() {
            out.extend(tables.get(&i).map(String::as_str));
            continue;
        }
        if i + 1 == a.statements.len() {
            let failed = include_str!("view-failed.js");
            let failed = crate::routes::select_template(failed, "login", login);
            let kinds = choose(
                crate::view_texts::heavy(plan),
                "/javascript|json/i",
                "/javascript/i",
            );
            let failed = failed.replace("/javascript/i", kinds);
            out.extend(failed.lines().map(str::trim));
            let guards = !plan.route_guards.is_empty();
            if login {
                out.push_str(&crate::events::compact_script(include_str!("view-late.js")));
            }
            if holds_waits(plan, blur) {
                // A guarded visit can outlive a session change even without a field.
                // Capture clears the old wait before the entry listener installs the new one.
                let retry = include_str!("blur-retry.js");
                let retry = crate::routes::select_template(retry, "page-fade", fades);
                let retry = crate::routes::select_template(&retry, "field-retry", blur);
                // The start of a guarded shell attaches these listeners after its question.
                let asked = guards && plan.facts.route_options.client_shell;
                let retry = crate::routes::select_template(&retry, "asked", asked);
                let retry = crate::routes::select_template(&retry, "login", login);
                out.push_str(&crate::routes::select_template(&retry, "guards", guards));
            } else {
                // `turn.reads` belongs to one wait (LLP 1172.007.001 D3).
                let turn = concat!(
                    "function turn(...a){const o=routeTop(),v=regionTurn(...a),p=v==='CommitRefused'&&turn.error?.regionPending;",
                    "if(routeTop()[0]!==o[0])regionVisit++;",
                    "if(!p){/*split-reads{*/if(turn.reads?.visit!==regionVisit)turn.reads?.drop();/*}split-reads*/regionSeen();return v;}",
                    "const to=turn.error.to,t=++regionVisit,u=location.href,tr=traversing;regionEntry=historyEntry().key;",
                    "/*split-reads{*/const reads=turn.reads;reads.visit=t;/*}split-reads*/",
                    "p.then(()=>{if(t!==regionVisit||tr===true&&u!==location.href)return;",
                    "/*page-fade{*/routeSlide(()=>{/*}else{*//*}page-fade*/traversing=tr;try{if(turn(...a)!=='Accepted')return}finally{traversing=false}",
                    "if(tr===true)routeRestore()/*page-fade{*/},!!tr)/*}else{*//*}page-fade*/},e=>regionFailed(e,to,tr,()=>t===regionVisit&&u===location.href))/*split-reads{*/.finally(reads.drop)/*}split-reads*/;",
                    "return 'Deferred'}",
                    "let regionScope,regionVisit=0,regionEntry;addEventListener('popstate',()=>{const k=historyEntry().key;if(!globalThis.navigation||k!==regionEntry){regionEntry=k;regionVisit++;}});",
                );
                out.push_str(&crate::routes::select_template(turn, "page-fade", fades));
            }
            out.push_str(concat!(
                "const regionArms=new Map();",
                "function regionArm(name){let f=regionArms.get(name);if(!f){const m=regionLoaded.get(name);",
                "if(!m)",
            ));
            out.push_str(pick(
                login,
                "if(regionFills(name))return regionFill(name);else ",
            ));
            out.push_str(
                "throw{regionPending:regionModule(name),to:routeTop()[2]+(routeTop()[5]?'#'+routeTop()[5]:'')};",
            );
            out.push_str(&format!(
                "regionArms.set(name,f=m.regionArm(regionScope??={{{fields}}}));}}return f}}"
            ));
        }
        let text = a.text(s);
        if i == turn {
            let rest = text
                .strip_prefix("function turn(")
                .ok_or("The library's turn is not one function declaration")?;
            out.push_str("function regionTurn(");
            out.push_str(rest);
        } else {
            out.push_str(text);
        }
        if !out.ends_with([';', '}']) {
            out.push(';');
        }
    }
    out.push('}');
    parses(&out)?;
    if let Some(kept) = kept {
        kept.views.clone_from(views);
        kept.scripts.insert(LIBRARY.into(), a);
    }
    Ok(Some(out))
}
