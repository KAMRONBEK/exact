//! Presses that a person makes on a page before its script has arrived.
//!
//! LLP 1172.011.000 §9 states the rule and its limits.
use super::{admission, ColdControls, Inert};
use crate::{
    active,
    control_emission::{choose, optional, pick, select, select_template},
    plan::Plan,
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{
    bytecode::Instruction, ActionsId, Code, EventKind, HandlersRow, NodesRow, Opcode, ResourcesId,
    SlotsId, Stdlib, StrId,
};
use std::collections::{BTreeMap, BTreeSet};

/// The buttons of a document whose early presses the page keeps, and why the others wait.
#[derive(Default)]
pub(crate) struct Presses {
    pub(crate) kept: BTreeSet<usize>,
    /// Those of them that a loop, a condition or a component holds.
    held: BTreeSet<usize>,
    /// Those that count only on the visit that the document shows: the action, or a loop or a
    /// condition around the button, uses the route.
    routed: BTreeSet<usize>,
    waiting: BTreeMap<usize, &'static str>,
    /// The start changes no loop and no condition, so each element stays what it is.
    still: bool,
    /// A kept press targets an element with focus(id) or selectText(id).
    pub(crate) focuses: bool,
}

pub(crate) fn presses<'a>(plan: &'a Plan) -> &'a Presses {
    // Selected arms change both the buttons and the arguments passed to them.
    // A subset of timers can change which state is safe to read.
    if plan.facts.route_arms.is_none() && plan.timers.is_whole() {
        plan.facts.view.whole_presses.get_or_init(|| sort(plan))
    } else {
        plan.facts.early_presses.get_or_init(|| sort(plan))
    }
}

/// What the presses of every page depend on, whatever its route shows.
pub(crate) struct Surroundings {
    /// The slots set by an action that is no press or submit.
    around: BTreeSet<u32>,
    /// Those of them that no edit sets either.
    moving: BTreeSet<u32>,
    commands: bool,
    contains_control: Vec<bool>,
}

impl Surroundings {
    fn new(plan: &Plan) -> Self {
        use EventKind::{Change, Input, Press, Submit};
        Self {
            // The browser can put a value into a field that the start then delivers as an edit.
            around: stores(plan, &[Press, Submit]),
            moving: stores(plan, &[Press, Submit, Input, Change]),
            commands: intrudes(plan),
            contains_control: control_ancestors(plan),
        }
    }
}

fn sort(plan: &Plan) -> Presses {
    #[cfg(test)]
    if plan.facts.route_arms.is_none() && plan.timers.is_whole() {
        crate::census::record_visit(&plan.facts.publication_work.press_sorts);
    }
    use EventKind::Press;
    let own;
    let Surroundings {
        around,
        moving,
        commands,
        contains_control,
    } = if plan.timers.is_whole() {
        let shared = &plan.facts.view.press_surroundings;
        shared.get_or_init(|| Surroundings::new(plan))
    } else {
        // A selection of timers can set fewer slots.
        own = Surroundings::new(plan);
        &own
    };
    let placement: Vec<_> = active::placement(plan).collect();
    let trip = routes(plan, placement.clone());
    let settles = settled(plan, placement, around);
    let mut presses = Presses {
        still: settles && !trip,
        ..Presses::default()
    };
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(handler) = authored(plan, &node)
            .find(|h| h.event == Press && crate::regions::included(plan, node.parent, node.arm))
        else {
            continue;
        };
        let tag = crate::projection::nodes::plan_element(plan, &node).map(|(tag, _)| tag);
        let why = if !tag.is_ok_and(|tag| tag == "button" || tag == "label") {
            "it is not a button or label element"
        } else if node.handlers.len > 1 {
            "it has another event handler"
        } else if contains_control[site] {
            "a control in it has an action of its own"
        } else if *commands {
            "another action of the app can run a command, which can open a dialog or change a field, before this press"
        } else {
            let codes = codes(plan, handler);
            let held = held(plan, &node);
            if !settled(plan, codes.clone(), moving) {
                "its action needs more than the state that the page shows"
            } else if !settles && held {
                "it is in a loop, a condition or a component, and a loop or condition of the app needs more than the state that the page shows"
            } else {
                presses.kept.insert(site);
                if held {
                    presses.held.insert(site);
                }
                if held && trip || routes(plan, codes.clone()) {
                    presses.routed.insert(site);
                }
                presses.focuses |=
                    plan.any_instruction(codes, |i| i.op == Opcode::Command && i.args[1] != 0);
                continue;
            }
        };
        presses.waiting.insert(site, why);
    }
    presses
}

/// Whether an action that is no press can run a command, or call a module, that may close a button
/// or change a field while the kept presses run. The start runs them in one task, together with
/// the media events of the document and the edits. So a timer, a key or a pointer comes later.
fn intrudes(plan: &Plan) -> bool {
    let events = plan.handlers.iter().filter(|h| !later(h.event));
    let actions = events.map(|h| h.action);
    let actions = actions.chain(plan.module_events.iter().map(|e| e.action));
    let codes = bodies(plan, actions.collect());
    plan.any_instruction(codes, |i| match i.op {
        Opcode::Send => !fetched(plan, StrId(i.args[1] as u32)),
        Opcode::Command => !harmless(plan.str(StrId(i.args[0] as u32))),
        _ => false,
    })
}

/// Whether this command closes no button and changes no field. What it does change, such as the
/// language, holds back only the presses that read it (`stays`).
fn harmless(command: &str) -> bool {
    matches!(
        command,
        "focus"
            | "blur"
            | "selectText"
            | "removeAllRanges"
            | "scrollIntoView"
            | "scrollBy"
            | "copyText"
            | "haptic"
            | "motion"
            | "setScheme"
            | "setLocale"
            | "setRootFontSize"
            | "preventDefault"
            | "stopPropagation"
    ) || exact_plan::SOUND_COMMANDS.contains(&command)
}

/// Whether only a later act of a person sends this event. A press and a submit are kept in turn.
/// The command of an event that is not listed, such as a scroll, holds back every button.
fn later(event: EventKind) -> bool {
    use EventKind::*;
    matches!(
        event,
        Press
            | Submit
            | Key
            | Keyup
            | Keycapture
            | Dblclick
            | Contextmenu
            | Longpress
            | Swipeleft
            | Swiperight
            | Pinch
            | Pinchrelease
            | Pan
            | Panrelease
            | Pancancel
            | Transformrelease
            | Detentrelease
            | Heightrelease
            | Reorderdrop
            | Hover
            | Pointerdowncapture
            | Pointerdown
            | Pointermove
            | Pointerup
            | Pointercancel
            | Wheel
            | Copy
            | Cut
            | Paste
            | Dragenter
            | Dragleave
            | Drop
    )
}

/// Whether this code reads or sets the route.
fn routes(plan: &Plan, codes: Vec<Code>) -> bool {
    let mut found = false;
    active::view_inputs(plan, codes, true, |op, id| {
        found |=
            matches!(op, Opcode::LoadSlot | Opcode::StoreSlot) && plan.router == Some(SlotsId(id));
    });
    found
}

/// How a page outside admission keeps an early choice of this control, unless the start can give
/// its element to another item, value or use.
pub(crate) fn picks(plan: &Plan, node: &NodesRow, request: bool) -> Option<super::Picks> {
    let still = presses(plan).still;
    let conditional = !still && held(plan, node);
    (!conditional || request).then_some(super::Picks {
        still,
        request: conditional,
    })
}

/// A control's own press does not reach its ancestors. Stop at a marked parent
/// because its ancestors are already marked too.
fn control_ancestors(plan: &Plan) -> Vec<bool> {
    let mut marked = vec![false; plan.nodes.len()];
    for node in plan.nodes.iter() {
        plan.count_shared_visits(1);
        if node.node_type == NodeType::Pressable as u8
            || !authored(plan, &node).any(|h| h.event == EventKind::Press)
            || crate::press_keys::widget(plan, &node)
        {
            continue;
        }
        for id in crate::mode::ancestry(plan, crate::mode::parent(plan, &node)) {
            if std::mem::replace(&mut marked[id.0 as usize], true) {
                break;
            }
        }
    }
    marked
}

/// The handlers as the source has them. A projection can turn a field's into a press.
fn authored<'a>(plan: &'a Plan, node: &NodesRow) -> impl Iterator<Item = &'a HandlersRow> + 'a {
    let handlers = node.handlers.iter();
    handlers.map(|id| &plan.handlers[id.0 as usize])
}

/// Whether a loop, a condition or a component holds this button. Its key in the document does not
/// say which item, value or use it belongs to. So all loops and conditions of the app must be
/// settled, and then the start gives the button no other one.
fn held(plan: &Plan, node: &NodesRow) -> bool {
    node.arm.is_some() || node.parent.is_some_and(|id| held(plan, &plan.node(id)))
}

/// The slots set by actions that run without one of these events, such as a timer's or that of an
/// image that has loaded. An answer to a request arrives after the kept presses.
fn stores(plan: &Plan, by: &[EventKind]) -> BTreeSet<u32> {
    let events = plan.handlers.iter().filter(|h| !by.contains(&h.event));
    let actions = events.map(|h| h.action);
    let actions = actions.chain(plan.timers.iter().map(|t| t.action));
    let actions = actions.chain(plan.module_events.iter().map(|e| e.action));
    let codes = bodies(plan, actions.collect());
    active::stores(plan, codes, false)
}

/// The code that a handler can run, and the arguments that it binds.
fn codes(plan: &Plan, handler: &HandlersRow) -> Vec<Code> {
    let args = handler.args.iter().map(|id| plan.arg(id).expr);
    args.chain(bodies(plan, vec![handler.action])).collect()
}

fn bodies(plan: &Plan, actions: Vec<ActionsId>) -> Vec<Code> {
    let mut codes = Vec::new();
    crate::plan::visit_actions(plan, actions, |_, code| codes.push(code));
    codes
}

/// Whether this code does the same once the script has run as it would have done at the press. It
/// only computes, sets state, moves the focus and sends requests to declared sources, from values
/// that the start of the script does not replace. The route is one of them on the visit that the
/// document shows (`Presses::routed`).
fn settled(plan: &Plan, codes: Vec<Code>, moving: &BTreeSet<u32>) -> bool {
    use Opcode as O;
    if plan.any_instruction(codes.clone(), |i| {
        i.op == O::Send && !declared(plan, StrId(i.args[1] as u32))
    }) {
        return false;
    }
    let mut settled = true;
    active::view_inputs(plan, codes, true, |op, id| {
        settled &= stays(plan, op, id) && !(op == O::LoadSlot && moving.contains(&id));
    });
    settled
}

/// The controls whose press, and the fields whose submit, can reach a command, or a module's
/// operation, that the browser refuses without a recent press. Then the other controls with a
/// press, if there are any of the first two.
pub(crate) fn late_presses(plan: &Plan) -> [String; 3] {
    let modules = &plan.facts.modules;
    let needs = |i: &Instruction| match i.op {
        Opcode::Send if modules.needs_press(plan, plan.str(StrId(i.args[1] as u32))) => true,
        _ => crate::commands::gated(plan, i),
    };
    let mut early = BTreeSet::new();
    let sites = |event| {
        let mut late = BTreeSet::new();
        for (site, node) in plan.nodes.iter().enumerate() {
            let mut own = authored(plan, &node)
                .filter(|h| h.event == event)
                .peekable();
            if own.peek().is_none() {
                continue;
            }
            if own.any(|h| plan.any_instruction(codes(plan, h), needs)) {
                late.insert(site);
            } else if event == EventKind::Press {
                early.insert(site);
            }
        }
        places(&late)
    };
    let [press, submit] = [EventKind::Press, EventKind::Submit].map(sites);
    let others = optional(!press.is_empty() || !submit.is_empty(), || places(&early));
    [press, submit, others]
}

/// Whether the app declares this source with a `url`. The browser, a module or a game answers
/// the other sources.
fn fetched(plan: &Plan, source: StrId) -> bool {
    plan.fetch_named(plan.str(source)).is_some()
}

/// Whether a request to this source leaves at once. With web sign-in, each one first waits for
/// the account.
fn declared(plan: &Plan, source: StrId) -> bool {
    fetched(plan, source) && !crate::admission::auth::declared(plan)
}

/// Whether an instruction with this first operand computes, sets state, moves the focus or sends a
/// request, and reads only the route and states that the start leaves alone. The start replaces a
/// stored state and the language. It also gives each resource a new placeholder, so an answer or
/// a pending flag does not count.
fn stays(plan: &Plan, op: Opcode, id: u32) -> bool {
    use Opcode as O;
    match op {
        O::Call => Stdlib::from_wire(id as u8)
            .is_some_and(|call| exact_core_eval::calls::pure(call) || moves(call)),
        O::Command => matches!(plan.str(StrId(id)), "focus" | "selectText"),
        O::LoadSlot => {
            let chosen = [plan.locale, plan.format].contains(&Some(SlotsId(id)));
            !chosen && !plan.slots[id as usize].persist
        }
        O::LoadParam | O::LoadItem | O::LoadIndex | O::LoadBound => true,
        O::StoreSlot | O::Send | O::SendKey | O::CallActionProp => true,
        O::Refresh => declared(plan, plan.resource(ResourcesId(id)).source),
        op => crate::bindings::keeps(op, id.into()),
    }
}

/// Whether this call reads its router, or gives the next one, and does nothing else.
fn moves(call: Stdlib) -> bool {
    use Stdlib::*;
    matches!(
        call,
        Top | Stack
            | Depth
            | Params
            | Fragment
            | SearchParam
            | Push
            | Replace
            | Go
            | Open
            | Back
            | Select
    )
}

/// The router that the history restores, if it does.
pub(super) const RESTORED: &str =
    "(globalThis.navigation?navigation.currentEntry?.getState():history.state)?.router";

/// The visit that a document outside admission shows, for the presses that use the route: its
/// address, and the number that the router gives to the next visit. The history restores another
/// router if a visit was made in between.
pub(crate) fn visit(plan: &Plan, runner: &exact_core_engine::DevStyleSnapshot) -> Option<String> {
    use exact_plan::Value;
    if presses(plan).routed.is_empty() {
        return None;
    }
    let tab = crate::routes::split::selected_tab(plan, runner)?;
    let (Value::Record(router), Value::Record(top)) = (tab.router, tab.stack.last()?) else {
        return None;
    };
    let (next, url) = (router.get(2)?.as_number()?, top.get(2)?.as_str()?);
    let url = crate::sanitize::escape_inline_script(&serde_json::to_string(url).ok()?);
    Some(format!(
        "q.at=({RESTORED}??{{next:{next}}}).next==={next}&&{url};"
    ))
}

/// Selects what a press belongs to: a button, or something inside one that takes the press itself.
/// An element with an action that is no native control carries `data-exact-press`.
/// Only one with an `href`, such as `use`, has no marker.
pub(crate) fn pressed(plan: &Plan) -> String {
    let own = pick(crate::press_keys::selected(plan), ",[data-exact-press]");
    let linked = plan.nodes.iter().filter(|node| {
        authored(plan, node).any(|h| h.event == EventKind::Press)
            && crate::plan::first_prop(plan, node, PropId::Href).is_some()
    });
    let tags = linked.filter_map(|node| crate::projection::nodes::plan_element(plan, &node).ok());
    let tags: BTreeSet<_> = tags.map(|(tag, _)| format!(",{tag}")).collect();
    let tags: String = tags.into_iter().filter(|tag| tag != ",a").collect();
    format!("button:enabled,a,input,select,textarea,label{own}{tags}")
}

/// These places in the source as the choices of a pattern.
fn places(sites: &BTreeSet<usize>) -> String {
    let sites: Vec<_> = sites.iter().map(usize::to_string).collect();
    sites.join("|")
}

/// The places of `chosen`, or as an error those of `all` that are not chosen, if these take less
/// space or at most a quarter more. Buttons written out row by row then add no entry for each
/// row. A button left out after the rows is named by its place, whose digits grow with them.
fn brief(chosen: &BTreeSet<usize>, all: impl IntoIterator<Item = usize>) -> Result<String, String> {
    let rest = all.into_iter().filter(|site| !chosen.contains(site));
    let (chosen, rest) = (places(chosen), places(&rest.collect()));
    if 4 * rest.len() <= 5 * chosen.len() {
        Err(rest)
    } else {
        Ok(chosen)
    }
}

/// A test of a kept press for being one of `chosen`: what to write if each one is, before a
/// pattern of the chosen places, and before a pattern of the others.
fn among(presses: &Presses, chosen: &BTreeSet<usize>, [every, of, except]: [&str; 3]) -> String {
    match brief(chosen, presses.kept.iter().copied()) {
        Ok(places) => format!("{of}/^({places})$/.test(at))"),
        Err(rest) if rest.is_empty() => every.into(),
        Err(rest) => format!("{except}/^({rest})$/.test(at))"),
    }
}

/// The places whose element the recorder can take for a button.
fn buttons<'a>(plan: &'a Plan) -> &'a [usize] {
    plan.facts.view.recorded_buttons.get_or_init(|| {
        let button = |(site, node): (usize, _)| {
            plan.count_shared_visits(1);
            let tag = crate::projection::nodes::plan_element(plan, &node).map(|(tag, _)| tag);
            tag.is_ok_and(|tag| tag == "button" || tag == "label")
                .then_some(site)
        };
        plan.nodes.iter().enumerate().filter_map(button).collect()
    })
}

/// Takes the edits and choices since the last press, which the next press then finds. A text that
/// the browser put back came with no event, so each field is read. A draft that Exact stores is
/// left to its own state, unless a person changed it.
pub(super) fn seal(cold: ColdControls) -> String {
    let stored = pick(
        cold.persisted_text,
        "&&!n.hasAttribute('data-exact-persist')",
    );
    let script = select_template(
        include_str!("early-seal.js"),
        "control.sample",
        cold.mounted_reader,
    )
    .replace("/*control.persisted*/", stored);
    script.lines().map(str::trim).collect()
}

/// Ends the recorder and drops what it holds.
pub(crate) fn forget(cold: ColdControls) -> &'static str {
    match (cold.queued, cold.picks.is_some()) {
        (true, true) => "r._log=r.onclick=null;r._picks?.end();",
        (true, false) => "r._log=r.onclick=null;",
        (false, picks) => pick(picks, "r._picks?.end();"),
    }
}

/// Runs the kept presses in order, each through the action its button has by then, and before
/// each one the edits and choices that a person made before it. An earlier press can have closed
/// the button, and the start can have given its element to another one if a loop or a condition
/// changes. The number in a key (`k`) names the place in the source. After a press has run, a
/// button in a loop or a condition can stand for something else or be gone, so its press counts
/// only if it is the first. A press that uses the route counts only on the visit that the document
/// showed. The browser has already run a button's own command, so this calls the action and does
/// not click again. A person who has moved the focus since a press keeps it. A button need not take
/// the focus itself, for example one with `retainFocus`, so the recorder notes where it was.
pub(super) fn drain(plan: &Plan, cold: ColdControls) -> String {
    let media = cold.logged("if(e.call){e(refused);continue;}");
    let presses = presses(plan);
    let kept = match brief(&presses.kept, buttons(plan).iter().copied()) {
        Ok(kept) => format!("({kept})"),
        Err(rest) if rest.is_empty() => "(\\d+)".into(),
        Err(rest) => format!("(?!(?:{rest})(?!\\d))(\\d+)"),
    };
    let held = !presses.held.is_empty();
    let first = optional(held, || {
        among(
            &presses,
            &presses.held,
            ["&&!ran", "&&!(ran&&", "&&(!ran||"],
        )
    });
    let (here, visit) = if presses.routed.is_empty() {
        ("", String::new())
    } else {
        (
            ",here=log.at===location.pathname+location.search+location.hash",
            among(
                &presses,
                &presses.routed,
                ["&&here", "&&(here||!", "&&(here||"],
            ),
        )
    };
    let (aim, run) = pick(
        presses.focuses,
        (
            ",aim=focusById,own=document.activeElement",
            "focusById=own===e.focused||own===document.body||n.contains(own)?aim:()=>{};try{n.onclick(e);}finally{focusById=aim;}",
        ),
    );
    let run = if run.is_empty() { "n.onclick(e);" } else { run };
    // The change of an earlier press waits for the slide's capture. A live press ends that too.
    let slide = plan.facts.route_options.slide;
    let settle = pick(slide, "slideFlush();");
    let done = pick(slide && cold.picks.is_some(), "if(rest.size)slideFlush();");
    let same = pick(!presses.still || cold.routed, "&&at===site(k)");
    let button = choose(cold.labelled, ":is(button:enabled,label)", "button:enabled");
    let open = match cold.inert {
        Inert::Ancestors => format!("n.matches('{button}:not([inert],[inert] *)')"),
        inert => format!("n.matches('{button}')&&!{}", inert.blocks("n")),
    };
    let (declared, ran) = pick(held, ("let ran;", "ran=1;"));
    let (rest, batch, deliver, last) = pick(
        cold.picks.is_some(),
        (
            ",rest=r._picks??[]",
            ",batch",
            "deliverPicks(batch);",
            "deliverPicks(rest);",
        ),
    );
    // A press can change the text of the focused field, as it does live. Activation holds that
    // field, so a field whose last text has run is released first.
    let release = pick(
        cold.picks.is_some() && cold.mounted_reader,
        "if(rest.sent){controlRelease(rest.sent);rest.sent=null;}",
    );
    format!(
        "function drain(refused){{const log=r._log||[]{rest},site=k=>/^n?{kept}(?!\\d)/.exec(k)?.[1]{here}{aim};{declared}r._log=r.onclick=null;for(const [n,e,k{batch}] of log){{{settle}{media}{deliver}if(refused)continue;const at=site(n._k??n.dataset.k??n.dataset.x);if(at{same}&&{open}&&n.onclick{first}{visit}){{{ran}{release}{run}}}}}{done}{last}}}"
    )
}

/// A field or choice without a reader stays out of the log, including on a history return.
/// The recorder keys a committed text change by its own entry so the next input in that field
/// starts a new draft without replacing the commit.
pub(crate) fn recorder(plan: &Plan, cold: ColdControls) -> String {
    let mut choices = BTreeSet::new();
    // The route name is known even on the published fallback. Every enclosing
    // arm must be a route guard for the choice to be independent of the answer.
    let route_only = std::cell::LazyCell::new(|| {
        let guards: BTreeSet<_> = crate::regions::route_guard_regions(plan)
            .into_iter()
            .collect();
        plan.arms_where(|_, region| guards.contains(&region.0))
    });
    let mut conditional = BTreeSet::new();
    let mut fields = BTreeSet::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        if !plan
            .events(&node)
            .any(|event| matches!(event, EventKind::Input | EventKind::Change))
        {
            continue;
        }
        match super::row_kind(plan, site, &node) {
            1 if cold.picked.is_some() => {
                if picks(plan, &node, false).is_some() {
                    choices.insert(site);
                } else if cold.picked.is_some_and(|p| p.request) {
                    choices.insert(site);
                    if !node.arm.is_some_and(|arm| route_only[arm.0 as usize]) {
                        conditional.insert(site);
                    }
                }
            }
            2 if cold.mounted_reader => {
                fields.insert(site);
            }
            _ => {}
        }
    }
    select(
        include_str!("early-picks.js"),
        &[
            ("control.fields", !fields.is_empty()),
            ("control.choices", !choices.is_empty()),
        ],
    )
    .replace(
        "/*control.conditional*/",
        &optional(!conditional.is_empty(), || {
            format!(
                "if(/^({})$/.test(at))p.request=picks;",
                places(&conditional)
            )
        }),
    )
    .replace("/*control.readers*/", &places(&fields))
    .replace("/*control.sites*/", &places(&choices))
}

/// Delivers the last choice of each control and the last text of each field, in the order in which
/// a person left them. The first turn has put the values of the state back, and so does the action
/// of an `input` before the `change`. The field's adoption (`ordinary_adoption`) says how its text
/// runs.
pub(super) fn deliver(picks: super::Picks, cold: ColdControls) -> String {
    let same = pick(
        !picks.still || cold.routed,
        "&&p.at===p.site(n._k??n.dataset.k??n.dataset.x)",
    );
    let script = select(
        include_str!("deliver-picks.js"),
        &[
            ("control.fields", cold.mounted_reader),
            ("control.choices", cold.picked.is_some()),
        ],
    )
    .replace("/*control.same*/", same)
    .replace(
        "/*control.valid*/",
        pick(picks.request, "&&(!p.request||p.request.answered)"),
    );
    script.lines().map(str::trim).collect()
}

/// What a page outside admission does with a press before its script runs.
#[derive(Clone, serde::Serialize)]
pub(crate) struct Report {
    kept: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waiting: Vec<Waiting>,
}

#[derive(Clone, serde::Serialize)]
struct Waiting {
    site: usize,
    why: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

pub(crate) fn report(
    plan: &Plan,
    cold: ColdControls,
    map: &contract::SourceMap,
    app: &std::path::Path,
) -> Option<Report> {
    if !admission::outside(plan) {
        return None;
    }
    let presses = presses(plan);
    if presses.kept.is_empty() && presses.waiting.is_empty() {
        return None;
    }
    let kept = cold.queued;
    let waiting = presses.waiting.iter().filter(|_| kept);
    let waiting = waiting.map(|(&site, &why)| Waiting {
        site,
        why,
        source: admission::press_range(plan, site, map, app)
            .map(|at| format!("{}:{}:{}", at.file, at.line, at.column)),
    });
    let waiting = waiting.collect();
    Some(Report { kept, waiting })
}

/// The build's lines: one for the pages that keep early presses, by the buttons that wait
/// there, and one for the other pages outside admission.
pub(crate) fn notes<'a>(reports: impl Iterator<Item = (&'a str, &'a Report)>) -> String {
    let mut rows = BTreeMap::<_, Vec<&str>>::new();
    for (file, report) in reports {
        let waiting = report.waiting.iter().map(|button| {
            let at = button.source.as_deref().unwrap_or("a button");
            format!("{at} ({})", button.why)
        });
        let waiting: Vec<_> = waiting.collect();
        let waiting = listed(waiting.iter().map(String::as_str).collect(), 5);
        rows.entry((report.kept, waiting)).or_default().push(file);
    }
    let mut text = String::new();
    for ((kept, waiting), files) in rows {
        let files = listed(files, 3);
        text.push_str(&format!("\nnote: early presses in {files}: "));
        if kept {
            text.push_str("the page keeps early presses on buttons and labels. It runs their actions in order with edits when the script starts. It skips a press if the control is closed, gone or can stand for something else, or if history can restore a different view or state.");
            if !waiting.is_empty() {
                text.push_str(" These actions wait for the script: ");
            }
        } else {
            text.push_str("a press runs no action before the page's script has run");
        }
        text.push_str(&waiting);
    }
    text
}

/// The first `most` items, and how many more there are.
pub(super) fn listed(items: Vec<&str>, most: usize) -> String {
    let (shown, more) = items.split_at(items.len().min(most));
    let mut text = shown.join(", ");
    if !more.is_empty() {
        text.push_str(&format!(" and {} more", more.len()));
    }
    text
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    const VIEW: &str = r#"type Window = {
  width: number,
}

component App:
  resource window = exactViewport() as shape Window
  state n = 0
  state draft = ""
  state saved = ""
  state looks = 0
  state visits = 0 persist
  state seen = visits
  derive words = saved.split(" ")
  action add:
    n = n + 1
  action edit(value: string):
    draft = value
  action save:
    saved = draft
  action clear:
    draft = ""
  action visit:
    visits = visits + 1
  action see:
    n = seen
  action fit:
    n = current(window) ? window.width : 0
  action down:
    n = n + 1
    scrollBy("rows", 0, 40)
  action find:
    saved = querySelectorAll("[data-testid~=\"item\"]").join(",")
  action look:
    looks = looks + 1
  action remove(row: number):
    n = row
  action store(value: string):
    saved = value
  view:
    column:
      button `Add ${n}` press=add
      input value=draft input=edit aria-label="Draft"
      button "Save" press=save
      button "Clear" press=clear
      button `Visit ${visits}` press=visit
      button "See" press=see
      button "Fit" press=fit
      button "Down" press=down
      button "Find" press=find
      button "Look" press=add focus=look
      button press=add aria-label="Outer":
        row role="button" press=add aria-label="Inner" width=20 height=20
      Pick(pick=add)
      Pick(pick=visit)
      Put(put=add)
      label role="button" press=add:
        text "Check"
        input type="checkbox" press=add aria-label="Tick"
      label role="button" press=add:
        text "Plain"
        input type="checkbox" aria-label="Quiet"
      input type="checkbox" checked=(looks > 3) aria-label="Full"
      for word in words key=word:
        button word press=store(word)
      text saved
// text

component Pick:
  props:
    pick: action
  view:
    button "Pick" press=pick

component Put:
  props:
    put: action
  view:
    button "Put" press=put
"#;

    const COPY: &str = r#"component App:
  state kept = 0 persist
  state seen = 0
  state n = 0
  state m = 0
  action loaded:
    seen = kept
  action add:
    n = n + 1
  action copy:
    m = seen
  action more:
    kept = kept + 1
  action reset:
    m = 0
  view:
    column:
      image "https://rows.example/a.png" alt="" load=loaded
      button `Add ${n}` id="add" press=add
      button "Reset" press=reset
      button "Copy" press=copy
      button "More" press=more
      text `${m} ${kept}`
"#;

    /// The page with an action that opens a dialog as soon as an image has loaded.
    fn commanded(source: &str) -> String {
        let dialog = "      dialog id=\"ask\" aria-label=\"Ask\":\n        text \"Sure?\"\n";
        source
            .replace("seen = kept\n", "seen = kept\n    showModal(\"ask\")\n")
            .replace("    column:\n", &format!("    column:\n{dialog}"))
    }

    /// Lines of text that compression cannot halve.
    fn text(lines: usize) -> String {
        let line = |line: usize| {
            let text = crate::chunk_api::digest(&line.to_le_bytes());
            format!("      text \"{text}\"\n")
        };
        (0..lines).map(line).collect()
    }

    fn build(lines: usize) -> (String, exact_op::Envelope) {
        let (mut files, built) = publish(&VIEW.replace("// text\n", &text(lines)));
        (files.remove("index.html").unwrap(), built)
    }

    fn publish(source: &str) -> (BTreeMap<String, String>, exact_op::Envelope) {
        let dir = tempfile::tempdir().unwrap();
        let manifest = r#"{"name":"P","app":{"id":"dev.exact.fixture.presses","name":"P"}}"#;
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let out = dir.path().join("site");
        let built = crate::build(&crate::tests::options(dir.path(), &out));
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let read = |file: &str| {
            Some((
                file.to_owned(),
                std::fs::read_to_string(out.join(file)).ok()?,
            ))
        };
        let files = ["index.html", "routes/1.html"];
        (files.into_iter().filter_map(read).collect(), built)
    }

    /// The source lines of the buttons that wait.
    fn lines(report: &serde_json::Value) -> Vec<usize> {
        let waiting = report["waiting"].as_array().unwrap().iter();
        let sources = waiting.map(|button| button["source"].as_str().unwrap());
        sources
            .map(|at| at.split(':').nth(1).unwrap().parse().unwrap())
            .collect()
    }

    fn line(source: &str, text: &str) -> usize {
        1 + source.lines().position(|l| l.contains(text)).unwrap()
    }

    #[test]
    fn a_page_of_any_size_keeps_early_presses() {
        for lines in [1, 600] {
            let (html, built) = build(lines);
            assert!(html.contains("const q=r._log=[];"));
            assert!(built.text.contains("buttons and labels"), "{}", built.text);
            let waiting = "These actions wait for the script: ";
            assert!(built.text.contains(waiting), "{}", built.text);
        }
    }

    #[test]
    fn a_button_that_does_more_than_set_state_waits_for_the_script() {
        let source = VIEW.replace("// text\n", &text(600));
        let (_, built) = publish(&source);
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(report["kept"], true);
        let reasons = report["waiting"].as_array().unwrap().iter();
        let reasons = reasons.map(|button| button["why"].as_str().unwrap());
        let waiting: Vec<_> = lines(report).into_iter().zip(reasons).collect();
        let more = "its action needs more than the state that the page shows";
        let expected = [
            ("press=visit", more),
            ("press=see", more),
            ("press=fit", more),
            ("press=down", more),
            ("press=find", more),
            ("focus=look", "it has another event handler"),
            ("\"Inner\"", "it is not a button or label element"),
            ("label role", "a control in it has an action of its own"),
            ("checkbox", "it is not a button or label element"),
            ("press=pick", more),
        ];
        assert_eq!(
            waiting,
            expected.map(|(text, why)| (line(&source, text), why))
        );
    }

    /// The places that the drain names, and whether they are the kept ones or the others.
    fn kept(html: &str) -> (bool, Vec<&str>) {
        let pattern = html.split_once("site=k=>/^n?(").unwrap().1;
        let (kept, pattern) = match pattern.strip_prefix("?!(?:") {
            Some(others) => (false, others),
            None => (true, pattern),
        };
        let sites = pattern.split_once(')').unwrap().0;
        (kept, sites.split('|').collect())
    }

    #[test]
    fn rows_written_out_add_nothing_to_the_script_that_runs_early_presses() {
        let drain = |rows: usize| {
            let mut source = String::from(
                r#"routes nav:
  tab home "/"
  notfound

component App:
  state n = 0
  action add:
    n = n + 1
  action home:
    nav = select(nav, "home")
  view:
    column:
      button "Add" press=add
      button "Home" press=home
      button "Plain"
      text `${n}`
      if top(nav).name == "home":
        column:
"#,
            );
            for row in 0..rows {
                source += &format!("          button \"Row {row}\" press=add\n");
            }
            let html = publish(&(source + &text(600)))
                .0
                .remove("index.html")
                .unwrap();
            let (_, drain) = html.split_once("function drain(").unwrap();
            drain.split_once("}function ").unwrap().0.to_owned()
        };
        let long = drain(64);
        assert_eq!(drain(8), long);
        assert!(long.contains("site=k=>/^n?(?!(?:"), "{long}");
        // A short list stays as it is.
        assert!(drain(1).contains("site=k=>/^n?("));
    }

    #[test]
    fn the_page_skips_the_buttons_that_the_report_names() {
        // On a page with routes, the publisher turns the field's own handler into a press.
        for routes in [
            "",
            "routes nav:\n  tab home \"/\"\n  notfound render=build\n\n",
        ] {
            let source = routes.to_owned() + &VIEW.replace("// text\n", &text(600));
            let (files, built) = publish(&source);
            let report = &built.result["control_needs"]["index.html"]["early_presses"];
            let waiting = report["waiting"].as_array().unwrap();
            assert!(!waiting.is_empty());
            let (kept, sites) = kept(&files["index.html"]);
            for button in waiting {
                let site = button["site"].to_string();
                assert_ne!(sites.contains(&site.as_str()), kept, "{site} {sites:?}");
            }
            // No page outside admission repairs the controls that nobody reads.
            assert!(!files["index.html"].contains("const unread="));
        }
    }

    #[test]
    fn a_row_and_a_component_wait_if_a_condition_reads_a_stored_state() {
        let row = "      for word in words key=word:\n";
        let list = "      for word in range(visits).map(i => `${i}`) key=word:\n";
        let condition = "      if visits > 3:\n        text \"Often\"\n";
        let key = "      for word in words key=`${word}${visits}`:\n";
        let typed = "      for word in draft.split(\" \") key=word:\n";
        assert!(VIEW.contains(row));
        for (rows, waits) in [
            (row.to_owned(), false),
            (list.to_owned(), true),
            (condition.to_owned() + row, true),
            (key.to_owned(), true),
            (typed.to_owned(), true),
        ] {
            let view = VIEW.replace("Pick(pick=visit)", "Pick(pick=add)");
            let source = view.replace(row, &rows).replace("// text\n", &text(600));
            let (_, built) = publish(&source);
            let report = &built.result["control_needs"]["index.html"]["early_presses"];
            let lines = lines(report);
            for button in ["press=store(word)", "press=pick"] {
                assert_eq!(
                    lines.contains(&line(&source, button)),
                    waits,
                    "{button} {rows}"
                );
            }
        }
    }

    #[test]
    fn a_press_waits_if_one_caller_binds_a_stored_value() {
        let waiting = |value| {
            let call = format!("Pick(pick=remove({value}))");
            let source = VIEW
                .replace("Pick(pick=add)", "Pick(pick=remove(n))")
                .replace("Pick(pick=visit)", &call);
            let compiled =
                contract::compile_at_tier(&source, contract::ComponentTier::Frames).unwrap();
            let plan = crate::plan::Plan::new(&compiled);
            super::presses(&plan).waiting.len()
        };
        assert_eq!(waiting("visits"), waiting("n") + 1);
    }

    #[test]
    fn a_button_that_calls_a_module_waits_for_the_script() {
        let source = r#"use readText, ClipboardText from "CLIPBOARD"
source save() -> string:
  url "https://feed.example/save"
  method "POST"

component App:
  mutation saved as shape string
  mutation pasted as shape ClipboardText
  action store:
    send saved = save()
  action paste:
    send pasted = readText()
  view:
    column:
      button "Save" press=store
      button "Paste" press=paste
"#;
        let source = source.replace("CLIPBOARD", exact_pkg_clipboard::PACKAGE_ID);
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("app.contract");
        std::fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path(&entry).unwrap();
        let plan = crate::plan::Plan::new(&compiled);
        let presses = super::presses(&plan);
        assert_eq!((presses.kept.len(), presses.waiting.len()), (1, 1));
        assert!(presses.kept.first() < presses.waiting.keys().next());
    }

    #[test]
    fn a_button_that_reads_what_another_event_writes_waits_for_the_script() {
        let source = COPY.to_owned() + &text(600);
        let (_, built) = publish(&source);
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(
            lines(report),
            ["press=copy", "press=more"].map(|t| line(&source, t))
        );
        // A command can open a dialog in front of a button or change a field, unless it moves the
        // focus or runs only when a person acts again.
        for (command, kept) in [
            (commanded(&source), false),
            (
                source.replace("seen = kept\n", "seen = kept\n    focus(\"add\")\n"),
                true,
            ),
            (
                commanded(&source).replace("load=loaded", "contextmenu=loaded"),
                true,
            ),
        ] {
            let (html, built) = publish(&command);
            let report = &built.result["control_needs"]["index.html"]["early_presses"];
            assert_eq!(report["kept"], kept);
            assert_eq!(html["index.html"].contains("function drain("), kept);
        }
    }

    #[test]
    fn only_a_command_that_can_run_before_a_press_and_close_a_button_holds_it_back() {
        // The handler, the command that its action runs, and whether the page keeps presses.
        for (handler, command, kept) in [
            ("focusin=other", "setScheme(\"dark\")", true),
            ("focusin=other", "setLocale(\"de\")", true),
            ("focusin=other", "setRootFontSize(18)", true),
            ("focusin=other", "removeAllRanges()", true),
            ("focusin=other", "motion(transition=\"none\")", true),
            ("focusin=other", "playSounds(hits)", true),
            ("focusin=other", "stopSounds()", true),
            ("focusin=other", "setSounds(gain=0.5)", true),
            ("focusin=other", "showModal(\"ask\")", false),
            ("focusin=other", "close(\"ask\")", false),
            ("scroll=other", "showModal(\"ask\")", false),
            (
                "gesture=\"swipe(left)\" swipeleft=other",
                "showModal(\"ask\")",
                true,
            ),
            (
                "gesture=\"swipe(right)\" swiperight=other",
                "showModal(\"ask\")",
                true,
            ),
            (
                "gesture=\"pinch(min-delta=0.05)\" pinchrelease=other",
                "showModal(\"ask\")",
                true,
            ),
            ("pan=other", "showModal(\"ask\")", true),
        ] {
            let values = match handler {
                _ if handler.contains("pinchrelease") => "(scale: number, x: number, y: number)",
                _ if handler.contains("scroll") || handler.contains("pan") => {
                    "(x: number, y: number)"
                }
                _ => "",
            };
            let source = format!(
                r#"type Hit = {{ src: string, at: number, gain: number, group: string }}
component App:
  state n = 0
  state said = ""
  state hits: Hit[] = []
  action add:
    n = n + 1
  action say:
    said = formatNumber(1234.5, "decimal")
  action other{values}:
    {command}
  view:
    column:
      dialog id="ask" aria-label="Ask":
        text "Sure?"
      column {handler} width=300 height=64:
        text "Card"
      button `Add ${{n}}` press=add
      button "Say" press=say
      text said
"#
            );
            let dir = tempfile::tempdir().unwrap();
            let entry = dir.path().join("app.contract");
            std::fs::write(&entry, source).unwrap();
            let speaks = command.starts_with("setLocale");
            if speaks {
                std::fs::create_dir(dir.path().join("strings")).unwrap();
                for tag in ["en", "de"] {
                    let table = dir.path().join(format!("strings/{tag}.json"));
                    std::fs::write(table, "{\"card\":\"Card\"}").unwrap();
                }
            }
            let (compiled, _) = contract::compile_path_mapped(&entry).expect(command);
            let plan = crate::plan::Plan::new(&compiled);
            let presses = super::presses(&plan);
            // "Say" reads the language, so it waits where that can change.
            let own = 2 - usize::from(speaks);
            let expected = if kept { own } else { 0 };
            assert_eq!(presses.kept.len(), expected, "{handler} {command}");
        }
    }

    /// The page as it is written with its recorder, or without it.
    fn projected(source: &str, keeps: bool) -> String {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("app.contract");
        std::fs::write(&entry, source).unwrap();
        let (plan, map) = contract::compile_path_mapped(&entry).unwrap();
        let runner = crate::projection::boot(plan, "/").unwrap();
        let mut census = crate::census::Census::default();
        census.keeps_early = keeps;
        let page =
            crate::projection::project(&runner, &map, dir.path(), &[], &mut census, true, false);
        let page = page.unwrap();
        page.html + &page.activation
    }

    #[test]
    fn a_page_without_a_queue_keeps_every_byte() {
        let admitted = COPY.replace("`Add ${n}`", "\"Add\"");
        for (source, outside) in [(admitted, false), (commanded(COPY), true)] {
            let compiled = contract::compile_inline(&source).unwrap();
            let plan = crate::plan::Plan::new(&compiled);
            assert_eq!(super::admission::outside(&plan), outside);
            assert!(projected(&source, true) == projected(&source, false));
        }
        let queued = projected(COPY, true);
        assert!(queued.contains("const q=r._log=[];"));
        assert!(queued != projected(COPY, false));
    }

    #[test]
    fn a_recorder_carries_only_the_readers_on_its_page() {
        let form = r#"component App:
  state draft = ""
  state on = false
  state n = 0
  action edit(value: string):
    draft = value
  action flip(value: bool):
    on = value
  action add:
    n = n + 1
  view:
    column:
      button `Add ${n}` press=add
      FIELD
"#;
        let build = |field: &str| {
            let source = form.replace("FIELD", field) + &text(600);
            publish(&source).0.remove("index.html").unwrap()
        };
        let text = build(r#"input value=draft input=edit aria-label="Draft""#);
        assert!(text.contains("const seal="));
        assert!(!text.contains("picks.site"));
        assert!(!text.contains("n[p.key]=p.value"));
        assert!(!text.contains("control.sample"));
        let choice = build(r#"input type="checkbox" checked=on change=flip aria-label="On""#);
        let seal = choice
            .split_once("const seal=")
            .unwrap()
            .1
            .split_once("return batch")
            .unwrap()
            .0;
        assert!(!seal.contains("querySelectorAll"));
        assert!(!choice.contains("const text=(n,input,change)"));
        assert!(!choice.contains("p.t?.run?.(p)"));
    }

    #[test]
    fn only_a_page_with_a_choice_outside_admission_keeps_choices() {
        let choice = r#"component App:
  state looks = 0 persist
  state kind = "a"
  state log = ""
  action pick(value: string):
    kind = value
    log = log + value
  view:
    column:
      select value=kind change=pick aria-label="Kind":
        option "A" value="a"
        option "B" value="b"
      LOOP
        select value=kind change=pick aria-label="Row":
          option "A" value="a"
          option "B" value="b"
      text log
"#;
        let still = choice.replace("LOOP", "for row in range(2) key=row:");
        let moving = choice.replace("LOOP", "for row in range(looks) key=row:");
        for source in [&still, &moving] {
            assert!(!projected(source, false).contains("_picks"));
        }
        let kept = projected(&still, true);
        let sites = |html: &str| {
            let sites = html.split_once("picks.site=k=>/^n?(").unwrap().1;
            sites.split_once(')').unwrap().0.split('|').count()
        };
        assert!(sites(&kept) == 2 && !kept.contains("p.at==="));
        // The start can give the select of a row to another row.
        let kept = projected(&moving, true);
        assert!(sites(&kept) == 1 && kept.contains("p.at===p.site("));
        // A choice that no action reads has nothing to run, so it is not kept.
        let unread = still.replacen(" change=pick", "", 1);
        assert_eq!(sites(&projected(&unread, true)), 1);
        let unread = still.replace(" change=pick", "");
        assert!(!projected(&unread, true).contains("_picks"));
        assert!(!projected(COPY, true).contains("_picks"));
    }

    #[test]
    fn the_buttons_share_one_table_of_component_arguments() {
        let mut source = String::from(
            r#"component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
"#,
        );
        for i in 0..20 {
            source += &format!("      button \"Add {i}\" press=add\n      Label(value=`${{n}}`)\n");
        }
        source += "component Label(value: string):\n  view:\n    text value\n";
        let compiled = contract::compile_inline(&source).unwrap();
        let plan = crate::plan::Plan::new(&compiled);
        assert_eq!(super::sort(&plan).kept.len(), 20);
        assert_eq!(plan.facts.publication_work.argument_tables.get(), 1);
    }

    #[test]
    fn a_button_that_uses_the_route_counts_on_the_visit_that_the_page_shows() {
        let source = r#"routes nav:
  tab home "/"
  notfound

component App:
  state tabs = 0
  state n = 0
  action add:
    n = n + 1
  action home:
    nav = select(nav, "home")
  action keep:
    tabs = nav.tabs.length
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Add" press=add
      button "Home" press=home
      button "Keep" press=keep
      button "Leave" press=leave
      text `${n} ${tabs}`
      if top(nav).name == "home":
        button "Here" press=add
"#;
        let source = source.to_owned() + &text(600);
        let (files, built) = publish(&source);
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(lines(report), [line(&source, "press=leave")]);
        let html = &files["index.html"];
        assert!(html.contains(".next===1&&\"/\";"));
        // Each list names the one kept button that it leaves out.
        let leave = report["waiting"][0]["site"].to_string();
        assert_eq!(kept(html), (false, vec![leave.as_str()]));
        let (_, free) = html.split_once("(here||/^(").unwrap();
        assert!(!free.split_once(')').unwrap().0.contains('|'));
        // A page without such a button names no visit.
        let plain = source.replace("nav = select(nav, \"home\")", "n = 0");
        let plain = plain.replace("tabs = nav.tabs.length", "tabs = 1");
        let plain = plain.replace("if top(nav).name == \"home\"", "if n < 9");
        assert!(!publish(&plain).0["index.html"].contains("q.at="));
    }

    #[test]
    fn a_page_that_loads_data_keeps_early_presses() {
        let source = r#"type Note = {
  title: string,
}

source load() -> Note:
  url "https://feed.example/note"

component App:
  state open = false
  state seen = false
  state title = ""
  resource note = load() as shape Note else empty()
  action toggle:
    open = !open
  action look:
    seen = pending(note)
  action keep:
    title = note.title
  action again:
    refresh note
  view:
    column:
      button press=toggle:
        text (open ? "Close" : "Open")
      button "Again" press=again
      button "Look" press=look
      button "Keep" press=keep
      text note.title
      text title
"#;
        let source = source.to_owned() + &text(600);
        let (files, built) = publish(&source);
        assert!(files["index.html"].contains("const q=r._log=[];"));
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(
            lines(report),
            ["press=look", "press=keep"].map(|t| line(&source, t))
        );
    }

    #[test]
    fn a_page_that_starts_later_keeps_early_presses() {
        let source = include_str!("../../../apps/web-fixture/delivery-turn/startup/app.contract");
        let rows = "      for tab in nav.tabs";
        let (files, built) = publish(&source.replacen(rows, &(text(600) + rows), 1));
        assert!(!files["routes/1.html"].contains("_log"));
        let needs = &built.result["control_needs"];
        // The first turn of this page can come after the end of the parse.
        assert!(files["index.html"].contains("if(!r._late){r._log="));
        assert_eq!(needs["index.html"]["early_presses"]["kept"], true);
        assert!(needs["routes/1.html"]["early_presses"].is_null());
    }
}
