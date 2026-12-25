//! Presses that a person makes on a large page before its script has arrived.
//!
//! LLP 1172.011.000 §9 states the rule and its limits.
use super::{admission, ColdControls};
use crate::{
    active,
    control_emission::{optional, pick},
    plan::Plan,
};
use exact_kernel_style::PropId;
use exact_plan::{
    bytecode::Instruction, ActionsId, Code, EventKind, HandlersRow, NodesRow, Opcode, ResourcesId,
    SlotsId, Stdlib, StrId,
};
use std::collections::{BTreeMap, BTreeSet};

/// The size in Brotli above which a page keeps early presses. A new connection usually sends ten
/// segments of 1,460 bytes before it waits for the browser (RFC 6928). A page that fits there
/// arrives together with its script. Of a larger page the browser can paint the buttons and
/// then wait. The publisher measures the strongest setting. A host that compresses faster, or
/// with gzip, sends about a tenth more, and the response head comes on top.
const FIRST_FLIGHT: usize = 12_500;

/// Which of these documents a connection can deliver in parts.
pub(crate) fn exceed_first_flight(
    documents: Vec<(String, Vec<u8>)>,
) -> Result<BTreeSet<String>, Box<exact_diag::Diagnostic>> {
    let documents = documents
        .iter()
        .map(|(file, html)| (file.clone(), html.as_slice()));
    let long = documents.filter(|(_, html)| html.len() > FIRST_FLIGHT);
    let (sizes, _) = crate::output_measure::measure_brotli_parallel(long.collect())?;
    let large = sizes.into_iter().filter(|(_, size)| *size > FIRST_FLIGHT);
    Ok(large.map(|(file, _)| file).collect())
}

/// The buttons of a document whose early presses a large page keeps, and why the others wait.
#[derive(Default)]
pub(crate) struct Presses {
    pub(crate) kept: BTreeSet<usize>,
    /// Those of them that a loop, a condition or a component holds.
    held: BTreeSet<usize>,
    waiting: BTreeMap<usize, &'static str>,
    /// The start changes no loop and no condition, so each element stays what it is.
    still: bool,
}

pub(crate) fn presses<'a>(plan: &'a Plan) -> &'a Presses {
    plan.facts.early_presses.get_or_init(|| sort(plan))
}

fn sort(plan: &Plan) -> Presses {
    use EventKind::{Change, Input, Press, Submit};
    // The browser can put a value into a field that the start then delivers as an edit.
    let around = others(plan, &[Press, Submit]);
    let commands = around.iter().any(|i| match i.op {
        Opcode::Send => !fetched(plan, StrId(i.args[1] as u32)),
        op => op == Opcode::Command,
    });
    let placement = active::placement(plan).collect();
    let still = settled(plan, placement, &stores(&around));
    let moving = stores(&others(plan, &[Press, Submit, Input, Change]));
    let mut presses = Presses {
        still,
        ..Presses::default()
    };
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(handler) = authored(plan, &node)
            .find(|h| h.event == Press && crate::regions::included(plan, node.parent, node.arm))
        else {
            continue;
        };
        let tag = crate::projection::nodes::plan_element(plan, &node).map(|(tag, _)| tag);
        let why = if !tag.is_ok_and(|tag| tag == "button") {
            "it is not a button element"
        } else if node.handlers.len > 1 {
            "it has another event handler"
        } else if commands {
            "another action of the app runs a command, which can reach any part of the page"
        } else if !settled(plan, codes(plan, handler), &moving) {
            "its action needs more than the state that the page shows"
        } else if !still && held(plan, &node) {
            "it is in a loop, a condition or a component, and a loop or condition of the app needs more than the state that the page shows"
        } else {
            presses.kept.insert(site);
            if held(plan, &node) {
                presses.held.insert(site);
            }
            continue;
        };
        presses.waiting.insert(site, why);
    }
    presses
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

/// The steps of the actions that run without one of these events, such as a timer's or that of an
/// image that has loaded. An answer to a request arrives after the kept presses.
fn others(plan: &Plan, by: &[EventKind]) -> Vec<Instruction> {
    let events = plan.handlers.iter().filter(|h| !by.contains(&h.event));
    let actions = events.map(|h| h.action);
    let actions = actions.chain(plan.timers.iter().map(|t| t.action));
    let actions = actions.chain(plan.module_events.iter().map(|e| e.action));
    let codes = actions.flat_map(|action| bodies(plan, action)).collect();
    active::walk(plan, codes)
}

/// The states that these steps set.
fn stores(steps: &[Instruction]) -> BTreeSet<u32> {
    let stores = steps.iter().filter(|i| i.op == Opcode::StoreSlot);
    stores.map(|i| i.args[0] as u32).collect()
}

/// The code that a handler can run, and the arguments that it binds.
fn codes(plan: &Plan, handler: &HandlersRow) -> Vec<Code> {
    let args = handler.args.iter().map(|id| plan.arg(id).expr);
    args.chain(bodies(plan, handler.action)).collect()
}

/// The code of an action, with the actions that the callers of its component pass and the
/// arguments that they bind.
fn bodies(plan: &Plan, action: ActionsId) -> Vec<Code> {
    let mut codes = Vec::new();
    let (mut seen, mut pending) = (BTreeSet::new(), vec![action]);
    while let Some(action) = pending.pop() {
        if !seen.insert(action.0) {
            continue;
        }
        let Some((def, prop)) = plan.component_action_prop(action) else {
            let body = plan.action(action).body;
            let calls = active::walk(plan, vec![body]).into_iter();
            let calls = calls.filter(|i| i.op == Opcode::CallActionProp);
            pending.extend(calls.map(|i| ActionsId(i.args[0] as u32)));
            codes.push(body);
            continue;
        };
        for frame in &plan.component_use_frames {
            if plan.component_use(frame.use_id).def != def {
                continue;
            }
            for passed in frame.action_args.iter().skip(prop as usize).take(1) {
                let passed = plan.component_use_action(passed);
                codes.extend(passed.curried.iter().map(|id| plan.arg(id).expr));
                pending.push(passed.target);
            }
        }
    }
    codes
}

/// Whether this code does the same once the script has run as it would have done at the press. It
/// only computes, sets state and sends requests to declared sources, from values that the start
/// of the script does not replace.
fn settled(plan: &Plan, codes: Vec<Code>, moving: &BTreeSet<u32>) -> bool {
    use Opcode as O;
    let mut settled = active::walk(plan, codes.clone())
        .iter()
        .all(|i| i.op != O::Send || declared(plan, StrId(i.args[1] as u32)));
    active::view_inputs(plan, codes, true, |op, id| {
        settled &= stays(plan, op, id) && !(op == O::LoadSlot && moving.contains(&id));
    });
    settled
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

/// Whether an instruction with this first operand computes, sets state or sends a request, and
/// reads only states that the start leaves alone. The start replaces a stored state, the
/// language and the route. It also gives each resource a new placeholder, so an answer or a
/// pending flag does not count.
fn stays(plan: &Plan, op: Opcode, id: u32) -> bool {
    use Opcode as O;
    match op {
        O::Call => Stdlib::from_wire(id as u8).is_some_and(exact_core_eval::calls::pure),
        O::LoadSlot => {
            let chosen = [plan.router, plan.locale, plan.format].contains(&Some(SlotsId(id)));
            !chosen && !plan.slots[id as usize].persist
        }
        O::LoadParam | O::LoadItem | O::LoadIndex | O::LoadBound => true,
        O::StoreSlot | O::Send | O::CallActionProp => true,
        O::Refresh => declared(plan, plan.resource(ResourcesId(id)).source),
        op => crate::bindings::keeps(op, id.into()),
    }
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

/// Runs the kept presses in order, each through the action its button has by then. An edit ends
/// the queue (`cold_doors`), so no press runs beside one. An earlier press can have closed the
/// button, and the start can have given its element to another one if a loop or a condition
/// changes. The number in a key (`k`) names the place in the source. After a press has run, a
/// button in a loop or a condition can stand for something else or be gone, so its press counts
/// only if it is the first. The browser has already run a button's own command, so this calls
/// the action and does not click again.
pub(super) fn drain(plan: &Plan, cold: ColdControls) -> String {
    let media = cold.logged("if(e.call){e(refused);continue;}");
    let presses = presses(plan);
    let kept = places(&presses.kept);
    let held = !presses.held.is_empty();
    let first = optional(held, || {
        format!("&&!(ran&&/^({})$/.test(at))", places(&presses.held))
    });
    let same = pick(!presses.still, "&&at===site(k)");
    let (declared, ran) = pick(held, ("let ran;", "ran=1;"));
    format!(
        "function drain(refused){{const log=r._log||[],site=k=>/^n?({kept})(?!\\d)/.exec(k)?.[1];{declared}r._log=r.onclick=r.oninput=null;for(const [n,e,k] of log){{{media}if(refused||log.off||!n)continue;const at=site(n._k??n.dataset.k??n.dataset.x);if(at{same}&&n.matches('button:enabled:not([inert],[inert] *)')&&n.onclick{first}){{{ran}n.onclick(e);}}}}}}"
    )
}

/// What a page outside admission does with a press before its script runs.
#[derive(serde::Serialize)]
pub(crate) struct Report {
    kept: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waiting: Vec<Waiting>,
}

#[derive(serde::Serialize)]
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
        text.push_str(match (kept, waiting.as_str()) {
            (false, _) => "a press runs no action before the page's script has run",
            (true, "") => "the page keeps each press on a button and runs its action once the script has run, unless something was entered in a field, the visit came back from history or the button is closed, gone or can stand for something else by then",
            (true, _) => "the page keeps a press on a button and runs its action once the script has run, unless something was entered in a field, the visit came back from history or the button is closed, gone or can stand for something else by then. These buttons wait for the script: ",
        });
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
      input type="checkbox" press=add aria-label="Tick"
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

    /// The page with an action that runs a command as soon as an image has loaded.
    fn commanded(source: &str) -> String {
        source.replace("seen = kept\n", "seen = kept\n    focus(\"add\")\n")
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
    fn only_a_page_above_the_first_flight_keeps_early_presses() {
        let (small, built) = build(1);
        assert!(!small.contains("_log"));
        assert!(built.text.contains("\nnote: early presses in index.html: a press runs no action before the page's script has run"), "{}", built.text);
        let (large, built) = build(600);
        assert!(large.contains("const q=r._log=[];"));
        assert!(built.text.contains("\nnote: early presses in index.html: the page keeps a press on a button and runs its action once the script has run, unless something was entered in a field, the visit came back from history or the button is closed, gone or can stand for something else by then. These buttons wait for the script: "), "{}", built.text);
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
            ("\"Inner\"", "it is not a button element"),
            ("checkbox", "it is not a button element"),
            ("press=pick", more),
        ];
        assert_eq!(
            waiting,
            expected.map(|(text, why)| (line(&source, text), why))
        );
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
            let kept = files["index.html"].split_once("/^n?(").unwrap().1;
            let kept: Vec<_> = kept.split_once(')').unwrap().0.split('|').collect();
            for button in waiting {
                let site = button["site"].to_string();
                assert!(!kept.contains(&site.as_str()), "{site} {kept:?}");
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
        // A command can open a dialog in front of a button or change a field.
        let command = commanded(&source);
        let (html, built) = publish(&command);
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(report["kept"], false);
        assert!(!html["index.html"].contains("function drain("));
    }

    /// The page as it is written if its size counts as large, or as small.
    fn projected(source: &str, large: bool) -> String {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("app.contract");
        std::fs::write(&entry, source).unwrap();
        let (plan, map) = contract::compile_path_mapped(&entry).unwrap();
        let runner = crate::projection::boot(plan, "/").unwrap();
        let mut census = crate::census::Census::default();
        census.large = large;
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
    fn a_button_that_uses_the_route_waits_for_the_script() {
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
  view:
    column:
      button "Add" press=add
      button "Home" press=home
      button "Keep" press=keep
      text `${n} ${tabs}`
"#;
        let source = source.to_owned() + &text(600);
        let (_, built) = publish(&source);
        let report = &built.result["control_needs"]["index.html"]["early_presses"];
        assert_eq!(
            lines(report),
            ["press=home", "press=keep"].map(|t| line(&source, t))
        );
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
    fn a_page_that_starts_later_keeps_no_early_presses() {
        let source = include_str!("../../../apps/web-fixture/delivery-turn/startup/app.contract");
        let rows = "      for tab in nav.tabs";
        let (files, built) = publish(&source.replacen(rows, &(text(600) + rows), 1));
        assert!(!files["routes/1.html"].contains("_log"));
        let needs = &built.result["control_needs"];
        // The first turn of this page waits for a request.
        assert!(!files["index.html"].contains("_log"));
        assert_eq!(needs["index.html"]["early_presses"]["kept"], false);
        assert!(needs["routes/1.html"]["early_presses"].is_null());
    }
}
