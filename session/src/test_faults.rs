//! Test-only selectors and the typed replies they deliver to the session.
use crate::request_json::{holds, Body};
use contract_syntax::{
    CallFailure as CallFault, CallFailureKind as CallWord, FetchAssertion, FetchCheck,
    FetchFailure as FetchWord, Span, Step,
};
use exact_core_plan::clipboard_identity;
use exact_engine_api::{
    CallFailure, CallFailureKind, CapabilityInfo, FailureKind, Reply, Ticket, Work,
};
use exact_engine_carrier::{Files, Folders, Given, Need, Nothing};
use exact_js_value::Shape;
use exact_session_api::ReplySelector;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
pub enum Failure {
    Fetch(FailureKind),
    Call(CallFailureKind),
}

impl Failure {
    pub fn reply(self, name: &str) -> Reply {
        match self {
            Self::Fetch(kind) => {
                let message = match kind {
                    FailureKind::Network => format!("fetch failed (driver fault): {name}"),
                    _ => format!("the verification world returned {kind:?} for {name}"),
                };
                Reply::Failed { kind, message }
            }
            Self::Call(kind) => Reply::Called(Err(CallFailure::new(
                kind,
                format!("{name}: the verification world returned {kind:?}"),
            ))),
        }
    }

    pub fn step(self, name: String) -> Step {
        let span = Default::default();
        match self {
            Self::Fetch(kind) => Step::FailFetch {
                prefix: name,
                kind: match kind {
                    FailureKind::Network => None,
                    FailureKind::Unsent => Some(FetchWord::Unsent),
                    FailureKind::Timeout => Some(FetchWord::Timeout),
                    FailureKind::Refused => Some(FetchWord::Refused),
                    FailureKind::Status => Some(FetchWord::Status),
                    FailureKind::Decode => Some(FetchWord::Decode),
                },
                times: Some(1),
                span,
            },
            Self::Call(kind) => Step::FailCall {
                source: name,
                kind: CallFault::Kind(match kind {
                    CallFailureKind::UnknownSource => CallWord::UnknownSource,
                    CallFailureKind::BadArguments => CallWord::BadArguments,
                    CallFailureKind::Unavailable => CallWord::Unavailable,
                }),
                times: 1,
                span,
            },
        }
    }
}

/// Whether a request got this reply instead of what the app asked for.
pub fn refused(reply: &Reply) -> bool {
    match reply {
        Reply::Failed { .. } | Reply::Called(Err(_)) => true,
        Reply::Response { status, .. } => !(200..300).contains(status),
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub work: Work<CapabilityInfo>,
    pub reply: Reply,
}

#[derive(Clone, Copy)]
pub enum Release<'a> {
    Fetch(&'a Work<CapabilityInfo>),
    Call(&'a str),
}

struct Armed {
    word: String,
    /// The line that arms it.
    at: Span,
    unmet: bool,
    reply: Result<Reply, Failure>,
    /// Scheduled response chunks when armed by `answer fetch ... parts [...]`.
    parts: Option<Vec<(u32, contract_syntax::StreamEvent)>>,
    // None means every release; Some(0) means exhausted.
    left: Option<u32>,
}

impl Armed {
    fn live(&self) -> bool {
        self.left != Some(0)
    }

    fn reply(&self, name: &str) -> Reply {
        self.reply.clone().unwrap_or_else(|kind| kind.reply(name))
    }

    fn take(&mut self, name: &str) -> Reply {
        self.accept();
        self.reply(name)
    }

    fn accept(&mut self) {
        self.left = self.left.map(|n| n - 1);
        self.unmet = false;
    }

    fn unmet(&self) -> Option<(Span, String)> {
        let why = || format!("line {}: `{}` matched no release", self.at.line, self.word);
        self.unmet.then(|| (self.at, why()))
    }
}

#[derive(Default)]
struct Filter {
    rule: Option<Armed>,
    releases: u64,
    headers: BTreeMap<String, bool>,
}

/// The length and text of the JSON that a request's body must hold, then the method. The last
/// filter that matches at a prefix is the most specific.
type Selector = (Option<(usize, String)>, Option<String>);

/// Fixture changes leave the observations at each prefix intact.
#[derive(Default)]
struct Prefixes {
    edges: HashMap<(usize, u8), usize>,
    entries: Vec<BTreeMap<Selector, Filter>>,
}

impl Prefixes {
    fn filters(&mut self, prefix: &str) -> &mut BTreeMap<Selector, Filter> {
        if self.entries.is_empty() {
            self.entries.push(BTreeMap::new());
        }
        let mut node = 0;
        for byte in prefix.bytes() {
            node = *self.edges.entry((node, byte)).or_insert_with(|| {
                self.entries.push(BTreeMap::new());
                self.entries.len() - 1
            });
        }
        &mut self.entries[node]
    }

    fn filter(&mut self, prefix: &str, method: &Option<String>) -> &mut Filter {
        (self.filters(prefix).entry((None, method.clone()))).or_default()
    }

    /// Every matching filter counts the release.
    fn release(&mut self, work: &Work<CapabilityInfo>) -> Option<&mut Armed> {
        let header_names = || work.headers.iter().map(|(name, _)| name);
        self.matching(work, |filter| {
            filter.releases += 1;
            for (name, present) in &mut filter.headers {
                *present = header_names().any(|key| key.eq_ignore_ascii_case(name));
            }
        })
    }

    /// Visit every matching filter. Only the most specific live rule replies.
    fn matching(
        &mut self,
        work: &Work<CapabilityInfo>,
        mut visit: impl FnMut(&mut Filter),
    ) -> Option<&mut Armed> {
        let mut node = 0;
        let mut best = None;
        for byte in work.url.bytes() {
            let Some(&next) = self.edges.get(&(node, byte)) else {
                break;
            };
            node = next;
            for (index, ((part, method), filter)) in self.entries[node].iter_mut().enumerate() {
                let other = method.as_ref().is_some_and(|m| m != &work.method);
                let fits = |(_, part): &(usize, String)| holds(&work.body, part);
                if other || !part.as_ref().is_none_or(fits) {
                    continue;
                }
                visit(filter);
                if filter.rule.as_ref().is_some_and(Armed::live) {
                    best = Some((node, index));
                }
            }
        }
        let (node, index) = best?;
        self.entries[node].values_mut().nth(index)?.rule.as_mut()
    }
}

/// The subject that a test signs in without an answer of its own.
pub(crate) const SUBJECT: &str = "fixture";

fn call_reply(shape: &Shape, json: &str) -> Result<Reply, String> {
    let value = exact_js_value::from_json_text(json, shape)?;
    Ok(Reply::Called(Ok(value.to_bytes())))
}

/// The reply of an account source with the fields of `json` that the app declares.
fn account_reply(shape: &Shape, json: &str) -> Result<Reply, String> {
    let mut answer: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if let (Shape::Record(fields), Some(answer)) = (shape, answer.as_object_mut()) {
        answer.retain(|name, _| fields.iter().any(|(field, _)| field == name));
    }
    call_reply(shape, &answer.to_string())
}

/// What an account source answers in a test, which starts signed out.
fn signed_out(source: &str) -> Option<&'static str> {
    Some(match source {
        "exactAccount" => r#"{"state":"signed-out","subject":"","error":""}"#,
        "exactSignIn" => {
            r#"{"ok":false,"code":"cancelled","message":"Offline test","retryable":false}"#
        }
        "exactSignOut" => r#"{"ok":true,"code":"","message":"","retryable":false}"#,
        _ => return None,
    })
}

fn account_sources(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = (&str, &exact_plan::SourcesRow, &'static str)> {
    plan.sources.iter().filter_map(|row| {
        let name = plan.str(row.name);
        Some((name, row, signed_out(name)?))
    })
}

fn clipboard_reads(plan: &exact_plan::Plan) -> Result<HashMap<String, Shape>, String> {
    plan.modules
        .iter()
        .filter(|m| {
            local(plan, m)
                && plan.str(m.package).strip_prefix("local/")
                    == Some(clipboard_identity::PACKAGE_ID)
                && plan.str(m.declared) == clipboard_identity::READ_TEXT
        })
        .map(|m| {
            let row = plan.source(m.source);
            Ok((
                plan.str(row.name).to_owned(),
                Shape::from_plan(plan, row.ty)?,
            ))
        })
        .collect()
}

/// Sign-in cannot leave the test process. An authored answer overrides the offline result.
pub fn offline_account(plan: &exact_plan::Plan) -> Result<HashMap<String, Reply>, String> {
    let mut replies = HashMap::new();
    for (name, row, json) in account_sources(plan) {
        let shape = Shape::from_plan(plan, row.ty)?;
        replies.insert(name.to_owned(), account_reply(&shape, json)?);
    }
    Ok(replies)
}

/// The remedy for a function that calls the global `fetch`, which `app.ts` has on no host
/// (LLP 1209.001 D1).
pub(super) fn import_fetch(message: &str) -> &'static str {
    if message.contains("ReferenceError: fetch is not defined") {
        ". app.ts has no global `fetch`. Use `import { fetch } from \"exact:http\"` in a function that an action calls with `send`, and grant its origin"
    } else {
        ""
    }
}

fn local(plan: &exact_plan::Plan, m: &exact_plan::ModulesRow) -> bool {
    !m.live && plan.str(m.package).starts_with("local/")
}

/// Whether app code (TypeScript or compiled) can call or subscribe to this module row.
fn imported(plan: &exact_plan::Plan, m: &exact_plan::ModulesRow) -> bool {
    let pkg = plan.str(m.package);
    if m.send {
        return local(plan, m) || pkg.starts_with("@exact/");
    }
    if m.live && (pkg.starts_with("@exact/") || pkg.starts_with("local/")) {
        let source = plan.str(plan.source(m.source).name);
        return !plan.resources.iter().any(|r| plan.str(r.source) == source);
    }
    false
}

pub(super) fn imported_modules(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ModulesRow> {
    plan.modules.iter().filter(|m| imported(plan, m))
}

fn is_stream(plan: &exact_plan::Plan, m: &exact_plan::ModulesRow) -> bool {
    m.live && !m.send && plan.str(m.package).starts_with("local/")
}

/// The streams that `app.ts` can read, which are those of the app's own modules.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn module_streams(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ModulesRow> {
    let own = |m: &&exact_plan::ModulesRow| {
        is_stream(plan, m) && !plan.str(m.package).starts_with("local/@")
    };
    plan.modules.iter().filter(own)
}

pub(super) fn local_stream<'a>(
    plan: &'a exact_plan::Plan,
    source: &str,
) -> Option<&'a exact_plan::SourcesRow> {
    plan.module_named(source)
        .filter(|m| is_stream(plan, m))
        .map(|m| plan.source(m.source))
}

pub(super) fn module_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = String> + '_ {
    let answers = |m: &&exact_plan::ModulesRow| local(plan, m) || imported(plan, m);
    calls(plan, plan.modules.iter().filter(answers))
}

/// The platforms on which the app has the call of `step`, as the remedy for a run without it.
pub(super) fn platforms_with_call(step: &Step, app: &Path) -> String {
    let has = |target: &&'static str| {
        let mode = crate::test_driver::CompileMode::AuthoredFor(target);
        let compiled = mode.compile_ported(&crate::test_driver::entry(app));
        compiled.is_ok_and(|compiled| {
            let (plan, map) = crate::test_driver::test_plan(&compiled);
            let step = std::slice::from_ref(step);
            crate::test_driver::undeclared_call(
                step,
                plan,
                &call_names(plan, map.module_aliases()),
                module_calls(plan),
                None,
            )
            .is_none()
        })
    };
    let on: Vec<_> = (contract::MODULE_TARGETS.iter().copied())
        .filter(has)
        .collect();
    on.first().map_or_else(String::new, |first| {
        let all = on.join(", ");
        format!(". The app has this call on {all}: add `--target {first}`, or indent this step under `on {all}` to skip it on other platforms")
    })
}

/// The same calls in a page's plan, which has the package names without `local/`.
pub(super) fn browser_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = String> + '_ {
    let answers = |m: &&exact_plan::ModulesRow| {
        let [package, operation, request] = [m.package, m.declared, m.request].map(|s| plan.str(s));
        local(plan, m)
            || imported(plan, m)
            || !m.live && contract::answers_in_tests(package, operation, request)
    };
    calls(plan, plan.modules.iter().filter(answers))
}

fn calls<'a>(
    plan: &'a exact_plan::Plan,
    modules: impl Iterator<Item = &'a exact_plan::ModulesRow> + 'a,
) -> impl Iterator<Item = String> + 'a {
    modules
        .map(|m| plan.str(plan.source(m.source).name).to_owned())
        .chain(account_sources(plan).map(|(name, ..)| name.to_owned()))
        .chain((plan.sources.iter()).filter_map(|s| {
            let name = plan.str(s.name);
            (exact_plan::NAMED_SENDS.iter())
                .any(|&(_, own)| own == name)
                .then(|| name.into())
        }))
}

/// The package and the exported name of a call that the package's compiled code answers. See
/// `exact_library_build::qualified_source`.
pub(crate) fn compiled_call(source: &str) -> Option<(&str, &str)> {
    let (package, exported) = source.split_once('.')?;
    package.contains('/').then_some((package, exported))
}

/// A test has no file scope. Count distinct sources for each spelling across
/// all the files of this target. A call omitted from its plan has no alias.
pub fn call_names<'a>(
    plan: &'a exact_plan::Plan,
    imports: &'a [(String, String)],
) -> BTreeMap<&'a str, Result<&'a str, String>> {
    let sources: BTreeSet<_> = plan.sources.iter().map(|s| plan.str(s.name)).collect();
    let mut choices: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in &plan.modules {
        let source = plan.str(plan.source(row.source).name);
        let exported = plan.str(row.declared);
        if source != exported {
            choices.entry(exported).or_default().insert(source);
        }
    }
    for source in &sources {
        if let Some((_, exported)) = compiled_call(source) {
            choices.entry(exported).or_default().insert(source);
        }
    }
    for (alias, source) in imports {
        if plan.module_named(source).is_some() || compiled_call(source).is_some() {
            choices.entry(alias).or_default().insert(source);
        }
    }
    for (written, own) in exact_plan::NAMED_SENDS {
        if sources.contains(own) && !sources.contains(written) {
            choices.entry(written).or_default().insert(own);
        }
    }
    let describe = |source: &str| match plan.module_named(source) {
        Some(row) => format!(
            "{} from {:?}",
            plan.str(row.declared),
            plan.str(row.package)
        ),
        None => match compiled_call(source) {
            Some((package, exported)) => format!("{exported} from {package:?}"),
            None => format!("app source {source:?}"),
        },
    };
    choices
        .into_iter()
        .map(|(name, mut calls)| {
            if sources.contains(name) {
                calls.insert(name);
            }
            let call = if calls.len() == 1 {
                Ok(*calls.first().unwrap())
            } else {
                let names = calls
                    .into_iter()
                    .map(describe)
                    .collect::<Vec<_>>()
                    .join(", ");
                Err(format!(
                    "The call {name:?} is ambiguous. It names {names}. \
                     Use a unique exported name or give the imports different aliases with `as`."
                ))
            };
            (name, call)
        })
        .collect()
}

/// Resolve a committed observation that has only the plan's names.
pub(crate) fn source_named<'a>(plan: &'a exact_plan::Plan, name: &'a str) -> &'a str {
    match call_names(plan, &[]).get(name) {
        Some(Ok(source)) => source,
        _ => name,
    }
}

fn plan_name(renamed: &HashMap<String, String>, call: &str) -> String {
    renamed.get(call).map_or(call, String::as_str).into()
}

#[derive(Clone, Default)]
pub(crate) struct Faults(Arc<Mutex<Table>>);

/// Whether `defer send slot` names a mutation.
pub(crate) fn sends(plan: &exact_plan::Plan, slot: &str) -> Result<(), String> {
    let declares = |name: &str| name.split('#').next() == Some(slot);
    if (plan.mutations.iter()).any(|m| declares(plan.str(m.name))) {
        return Ok(());
    }
    Err(format!(
        "No component has a mutation `{slot}`. In `send saved = save()`, the name is `saved`."
    ))
}

/// Unlike source fixtures, these replies belong to one engine launch. Only the
/// session thread can hold or release an answer against its live capabilities.
/// A key is a declared name. Each use of a component numbers its own slot, as in `saved#2`.
pub(crate) struct DeferredSends<E = Ready>(BTreeMap<String, Held<E>>);

impl<E> Default for DeferredSends<E> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<E> DeferredSends<E> {
    pub fn defer(&mut self, slot: String) -> Result<(), String> {
        if self.0.contains_key(&slot) {
            return Err(format!(
                "Already deferring `{slot}`. Use `release send {slot}` first."
            ));
        }
        self.0.insert(slot, Vec::new());
        Ok(())
    }

    pub fn release(&mut self, slot: &str) -> Result<Held<E>, String> {
        let why = || format!("No deferral for `{slot}`. Use `defer send {slot}` before the send.");
        self.0.remove(slot).ok_or_else(why)
    }

    pub fn replies(&mut self, slot: &str) -> Option<&mut Held<E>> {
        self.0.get_mut(slot.split('#').next()?)
    }
}

impl DeferredSends {
    pub fn holds(&self, work: &Work<CapabilityInfo>) -> bool {
        self.0
            .get(work.target.split('#').next().unwrap_or_default())
            .is_some_and(|ready| ready.iter().any(|r| r.capability == work.capability))
    }

    pub fn retain_live(&mut self, live: &BTreeSet<Ticket>, retire: impl FnMut(Ticket, Reply)) {
        retain_live(self.0.values_mut(), live, retire);
    }

    pub fn counts(&self) -> BTreeMap<String, usize> {
        self.0
            .iter()
            .filter(|(_, ready)| !ready.is_empty())
            .map(|(slot, ready)| (slot.clone(), ready.len()))
            .collect()
    }
}

/// Replies in the order they became ready.
pub(crate) type Held<E = Ready> = Vec<E>;

pub(crate) struct Ready {
    pub capability: CapabilityInfo,
    pub reply: Reply,
    /// The request of `app.ts` that the reply answers. Without one, it answers the capability.
    pub request: Option<u64>,
}

/// Hand the replies whose work is over to `retire`. A request ends with its function.
fn retain_live<'a>(
    held: impl Iterator<Item = &'a mut Held>,
    live: &BTreeSet<Ticket>,
    mut retire: impl FnMut(Ticket, Reply),
) {
    for ready in held {
        let over = |r: &mut Ready| r.request.is_none() && !live.contains(&r.capability.ticket);
        for ended in ready.extract_if(.., over) {
            retire(ended.capability.ticket, ended.reply);
        }
    }
}

fn fetch_word(prefix: &str, method: &Option<String>) -> String {
    match method {
        Some(m) => format!("fetch {prefix:?} method {m}"),
        None => format!("fetch {prefix:?}"),
    }
}

/// A selector as a test spells it after `defer`.
pub(crate) fn selector_word(selector: &ReplySelector) -> String {
    match selector {
        ReplySelector::Fetch(prefix, method) => fetch_word(prefix, method),
        ReplySelector::Call(name) => format!("call {name:?}"),
    }
}

/// How closely a selector fits. The longest prefix wins, then the one with a method.
fn fit(selector: &ReplySelector, work: &Work<CapabilityInfo>) -> Option<(usize, bool)> {
    let is_call = work.method == crate::state::CALL;
    match selector {
        ReplySelector::Fetch(prefix, method) => (!is_call
            && work.url.starts_with(prefix)
            && method.as_ref().is_none_or(|m| *m == work.method))
        .then_some((prefix.len(), method.is_some())),
        ReplySelector::Call(name) => (is_call && work.url == *name).then_some((0, false)),
    }
}

/// Replies that belong to one engine launch, held under the selector that took them.
pub(crate) struct DeferredReplies<E = Ready> {
    /// The flag is set once the deferral has held a reply.
    rules: BTreeMap<ReplySelector, (bool, Held<E>)>,
    /// Selectors whose deferral took its first reply since `take_met`.
    met: Vec<ReplySelector>,
}

impl<E> Default for DeferredReplies<E> {
    fn default() -> Self {
        Self {
            rules: BTreeMap::new(),
            met: Vec::new(),
        }
    }
}

impl<E> DeferredReplies<E> {
    pub fn defer(&mut self, selector: ReplySelector) -> Result<(), String> {
        if self.rules.contains_key(&selector) {
            let word = selector_word(&selector);
            return Err(format!(
                "Already deferring `{word}`. Use `release {word}` first."
            ));
        }
        self.rules.insert(selector, Default::default());
        Ok(())
    }

    /// Where the reply to `work` waits, if a deferral names it.
    pub fn matching(&mut self, work: &Work<CapabilityInfo>) -> Option<&mut Held<E>> {
        let rules = self.rules.iter_mut();
        let matching =
            rules.filter_map(|(selector, rule)| Some((fit(selector, work)?, selector, rule)));
        let (_, selector, (met, held)) = matching.max_by_key(|(fit, ..)| *fit)?;
        if !std::mem::replace(met, true) {
            self.met.push(selector.clone());
        }
        Some(held)
    }

    pub fn release(
        &mut self,
        selector: &ReplySelector,
        times: Option<u32>,
    ) -> Result<Held<E>, String> {
        let word = selector_word(selector);
        let missing = || format!("No deferral for `{word}`. Use `defer {word}` first.");
        let Some(times) = times else {
            return Ok(self.rules.remove(selector).ok_or_else(missing)?.1);
        };
        let (_, held) = self.rules.get_mut(selector).ok_or_else(missing)?;
        if held.len() < times as usize {
            return Err(format!(
                "`release {word} times {times}` found {} pending",
                held.len()
            ));
        }
        Ok(held.drain(..times as usize).collect())
    }

    pub fn retain(&mut self, live: impl Fn(&E) -> bool) {
        for (_, held) in self.rules.values_mut() {
            held.retain(&live);
        }
    }

    pub fn take_met(&mut self) -> Vec<ReplySelector> {
        std::mem::take(&mut self.met)
    }
}

impl DeferredReplies {
    /// Keep a reply that became ready, or give it back if no deferral names it.
    pub fn hold(
        &mut self,
        work: &Work<CapabilityInfo>,
        reply: Reply,
        request: Option<u64>,
    ) -> Result<(), Reply> {
        let Some(held) = self.matching(work) else {
            return Err(reply);
        };
        held.push(Ready {
            capability: work.capability.clone(),
            reply,
            request,
        });
        Ok(())
    }

    pub fn holds(&self, ticket: &Ticket) -> bool {
        let mut held = self.rules.values().flat_map(|(_, held)| held);
        held.any(|r| r.request.is_none() && r.capability.ticket == *ticket)
    }

    pub fn retain_requests(&mut self, waits: impl Fn(u64) -> bool) {
        self.retain(|r| r.request.is_none_or(&waits));
    }

    pub fn retain_live(&mut self, live: &BTreeSet<Ticket>, retire: impl FnMut(Ticket, Reply)) {
        retain_live(self.rules.values_mut().map(|(_, held)| held), live, retire);
    }
}

#[derive(Default)]
pub(crate) struct Table {
    /// The date and zone that `app.ts` reads.
    pub clock: Option<exact_js_ibex::TestClock>,
    pub console: crate::test_driver::console::Console,
    fetch: Prefixes,
    /// Each `defer fetch` or `defer call` that has held no reply. A reload drops its rule and
    /// keeps this.
    idle_defers: Vec<(ReplySelector, Span)>,
    pub streams: HashMap<String, crate::state::streams::Fixture>,
    pub streams_prepared: bool,
    pub event_resources: BTreeSet<String>,
    /// What the loops of `app.ts` get, by the source of the stream.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub loops: HashMap<String, crate::scripts::loops::Fixture>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub servers: crate::scripts::sockets::Servers,
    /// While any response is armed, every live request needs a local reply.
    active_answers: usize,
    /// A tool needs its replies before the driver can check the outcome.
    pub calling_tool: bool,
    permission: Option<contract::test_permission::Permission>,
    call_shapes: HashMap<String, Option<(Shape, bool)>>,
    granted: Option<bool>,
    accounts: HashMap<String, Reply>,
    signed_in: Option<Reply>,
    pub secrets: crate::test_driver::secrets::Secrets,
    /// The folder for the files of a Rust data source, once it asks.
    files: Option<tempfile::TempDir>,
    /// Each armed `fail secret` by name, and its line.
    secret_faults: BTreeMap<String, Span>,
    pub secret_headers: BTreeMap<Ticket, String>,
    /// Requests this launch refused because the case's store lacks their secret.
    pub unsigned: BTreeSet<Ticket>,
    /// The calls that the session actor answered, and whether the last request before the answer
    /// failed. Another call can have made that request.
    pub settled: BTreeMap<Ticket, bool>,
    modules: Vec<String>,
    /// The sources whose calls this platform refuses unless a press starts them.
    pub presents: BTreeSet<String>,
    /// The resources whose source answers an `Image`.
    pictures: BTreeSet<String>,
    /// The app's folder, whose pictures `answer fetch` names.
    pub root: PathBuf,
    browser: bool,
    /// The unambiguous spellings from [`call_names`].
    renamed: HashMap<String, String>,
    /// The sources that read the clipboard, which in a test holds only what the app copied.
    clipboard_reads: HashMap<String, Shape>,
    pub copied: Option<String>,
    calls: HashMap<String, Armed>,
    /// The target and error of the last failed app call, until that target succeeds.
    pub failed_call: Option<(String, String)>,
    pub hits: Vec<Hit>,
    /// The directory of the test's files.
    pub fixtures: std::path::PathBuf,
    /// The files that `pick` steps chose in this launch, by their `app:/` paths.
    pub picked: HashMap<String, std::path::PathBuf>,
    /// The `pick` steps of this test so far, which number the paths of their files.
    pub picks: usize,
    /// The line that answers each request or call of this launch, also while a deferral holds it.
    pub answers: BTreeMap<Ticket, Span>,
    pub active_step: Span,
    pub unpresented_command: Option<String>,
    pub watch_failures: bool,
    pub before_data: bool,
    pub hold_browser: bool,
    pub carrier_asks: usize,
    pub errors: Vec<(Span, String)>,
    #[cfg(test)]
    counts: tests::Counts,
}

impl Faults {
    pub fn watching(test: &contract_syntax::TestDecl) -> Self {
        let mut table = Table::default();
        for step in &test.steps {
            table.hold_browser |= matches!(step, Step::DismissBrowser { .. });
            if let Step::AnswerEvents { resource, .. } = step {
                table.event_resources.insert(resource.clone());
            }
            if let Step::AnswerCall { source, .. } = step {
                table.call_shapes.insert(source.clone(), None);
            }
            if let Step::ExpectFetch { assertion, .. } = step {
                let filter = table.fetch.filter(&assertion.prefix, &assertion.method);
                if let FetchCheck::HasHeader(name) = &assertion.check {
                    filter.headers.insert(name.clone(), false);
                }
            } else if matches!(
                step,
                Step::ExpectNoFailures { .. } | Step::ExpectRefusal { .. }
            ) {
                table.watch_failures = true;
            }
        }
        table.active_step = test.span;
        Self(Arc::new(Mutex::new(table)))
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, Table> {
        self.0.lock().expect("test driver fault table")
    }
}

impl Table {
    /// An error belongs to the step running when it arises.
    pub fn error(&mut self, why: String) {
        self.errors.push((self.active_step, why));
    }

    pub(super) fn missing_module(&mut self, source: &str) -> CallFailure {
        let named = self
            .renamed
            .iter()
            .filter_map(|(name, planned)| (planned == source).then_some(name.as_str()))
            .min()
            .unwrap_or(source);
        let why = format!("No double for {named:?}. Add an answer call or fail call step.");
        self.error(why.clone());
        CallFailure::new(CallFailureKind::Unavailable, why)
    }

    /// Only the enclosing TypeScript call has an engine ticket to record in `hits`.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn local_reply(
        &mut self,
        source: &str,
        provider: bool,
    ) -> Option<Result<Vec<u8>, CallFailure>> {
        // A depleted fixture still owns its operation.
        if provider && !self.calls.contains_key(source) {
            return None;
        }
        let Some((armed, name)) = self.lookup(Release::Call(source)) else {
            return Some(Err(self.missing_module(source)));
        };
        let Reply::Called(result) = armed.take(name) else {
            unreachable!("a call fixture always returns a call reply")
        };
        Some(result)
    }

    /// Reply to a request from `app.ts`. The function waits for the reply, so a request with
    /// none always fails the test.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn send(&mut self, work: &Work<CapabilityInfo>) -> Result<Reply, String> {
        let Some(reply) = self.scripted(work) else {
            return Err(self.missing_reply(work));
        };
        self.hits.push(Hit {
            work: work.clone(),
            reply: reply.clone(),
        });
        Ok(reply)
    }

    /// Whether a step replies to this request, which no filter counts yet.
    pub fn replies_to(&mut self, work: &Work<CapabilityInfo>) -> bool {
        self.fetch.matching(work, |_| ()).is_some()
    }

    /// Scheduled streaming parts for a matching `answer fetch ... parts [...]` rule, if any.
    pub fn fetch_parts(
        &mut self,
        work: &Work<CapabilityInfo>,
    ) -> Option<Vec<(u32, contract_syntax::StreamEvent)>> {
        self.fetch.matching(work, |_| ())?.parts.clone()
    }

    /// The reply that a step has for a request from `app.ts`.
    pub fn scripted(&mut self, work: &Work<CapabilityInfo>) -> Option<Reply> {
        let (armed, name) = self.lookup(Release::Fetch(work))?;
        let reply = armed.take(name);
        if let Reply::Failed {
            kind: kind @ (FailureKind::Status | FailureKind::Decode),
            ..
        } = &reply
        {
            let word = format!("{kind:?}").to_lowercase();
            self.error(format!(
                "app.ts reads the response to {} {} itself, so `fail fetch` cannot fail it `as {word}`. Give the response with `answer fetch`.",
                work.method, work.url
            ));
        }
        Some(reply)
    }

    pub fn missing_reply(&mut self, work: &Work<CapabilityInfo>) -> String {
        let (method, url) = (&work.method, &work.url);
        let sent = std::str::from_utf8(&work.body).unwrap_or_default();
        let request = format!("{method} {url} {sent}");
        let request = request.trim_end();
        let why = format!("No reply for {request}. Add `answer fetch` or `fail fetch`.");
        self.error(why.clone());
        why
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn called(&mut self, target: String, result: &Result<Vec<u8>, CallFailure>) {
        match result {
            Err(failure) => self.failed_call = Some((target, failure.message.clone())),
            Ok(_) => drop(self.failed_call.take_if(|(failed, _)| *failed == target)),
        }
    }

    /// Why an expected request may not have left: what stopped the last failed app call.
    pub fn unsent(&self) -> String {
        let Some((_, message)) = &self.failed_call else {
            return String::new();
        };
        let first = message.lines().next().unwrap_or_default();
        format!(
            ". The last failed app call: {first}{}",
            import_fetch(message)
        )
    }

    pub fn check_fetch(&mut self, assertion: &FetchAssertion) -> Option<String> {
        let unsent = self.unsent();
        let prefix = &assertion.prefix;
        let filter = &self.fetch.filters(prefix)[&(None, assertion.method.clone())];
        let actual = filter.releases;
        let target = || fetch_word(prefix, &assertion.method);
        match &assertion.check {
            FetchCheck::Times(n) if actual != u64::from(*n) => {
                let why = if actual < u64::from(*n) { &*unsent } else { "" };
                Some(format!("{} expected {n}, got {actual}{why}", target()))
            }
            FetchCheck::HasHeader(_) if actual == 0 => {
                Some(format!("no matching {}{unsent}", target()))
            }
            FetchCheck::HasHeader(name) if !filter.headers[name] => {
                Some(format!("last {} missing header {name:?}", target()))
            }
            _ => None,
        }
    }

    /// The browser has native modules of its own, so their calls need no double.
    pub fn prepare_browser(
        &mut self,
        plan: &exact_plan::Plan,
        names: BTreeMap<&str, Result<&str, String>>,
    ) -> Result<(), String> {
        self.prepare_calls(plan, names)?;
        self.browser = true;
        self.modules.clear();
        self.clipboard_reads.clear();
        Ok(())
    }

    pub fn prepare_calls(
        &mut self,
        plan: &exact_plan::Plan,
        names: BTreeMap<&str, Result<&str, String>>,
    ) -> Result<(), String> {
        self.hold_browser = self.hold_browser
            && plan.sources.iter().any(|s| {
                let result = plan.type_(s.ty);
                plan.str(s.name) == "openBrowser"
                    && plan.str(result.name) == "BrowserResult"
                    && s.params.len == 1
                    && plan
                        .type_(plan.source_params[s.params.start as usize].ty)
                        .kind
                        == exact_plan::TypeKind::String
                    && Shape::from_plan(plan, s.ty)
                        == Ok(Shape::record(vec![("action".into(), Shape::String)]))
            });
        self.permission = contract::test_permission::permission(plan);
        self.modules = module_calls(plan).collect();
        self.renamed.clear();
        for (alias, result) in names {
            match result {
                Ok(name) => {
                    self.renamed.insert(alias.to_owned(), name.to_owned());
                }
                Err(why) if self.call_shapes.contains_key(alias) => return Err(why),
                Err(_) => {}
            }
        }
        self.clipboard_reads = clipboard_reads(plan)?;
        self.accounts = offline_account(plan)?;
        self.pictures = (plan.resources.iter())
            .filter(|r| {
                let fetch = plan.fetch_named(plan.str(r.source));
                fetch.is_some_and(|f| plan.answers_picture(f))
            })
            .map(|r| plan.str(r.name).to_owned())
            .collect();
        self.secret_headers.clear();
        self.unsigned.clear();
        self.settled.clear();
        self.answers.clear();
        let mut sources = plan.sources.iter();
        if let Some(row) = sources.find(|row| plan.str(row.name) == "exactAccount") {
            let shape = Shape::from_plan(plan, row.ty)?;
            let json = format!(r#"{{"state":"signed-in","subject":"{SUBJECT}","error":""}}"#);
            self.signed_in = Some(account_reply(&shape, &json)?);
        }
        for (name, shape) in &mut self.call_shapes {
            let source = self.renamed.get(name).unwrap_or(name);
            let row = plan
                .sources
                .iter()
                .find(|s| plan.str(s.name) == source)
                .ok_or_else(|| format!("No source declared for {name}"))?;
            let call = match plan.module_named(source) {
                Some(m) => Some((plan.str(m.package), plan.str(m.declared))),
                None => compiled_call(source),
            };
            let capture = call == Some(("local/screen-capture", "captureScreens"));
            *shape = Some((Shape::from_plan(plan, row.ty)?, capture));
        }
        Ok(())
    }

    /// The plan's name of the call that a test names.
    pub fn plan_name(&self, call: &str) -> String {
        plan_name(&self.renamed, call)
    }

    /// Sign in or out, as a reply that reached the app says.
    pub fn follow_account(&mut self, change: Option<bool>) {
        let done = change.map_or(Ok(()), |signed_in| self.secrets.set_signed_in(signed_in));
        if let Err(why) = done {
            self.error(why);
        }
    }

    pub fn arm(&mut self, step: &Step) -> bool {
        if crate::test_driver::host_answer(step).is_some() {
            return false;
        }
        if let Step::Prefer { name, value, span } = step {
            if self.permission.as_ref().is_some_and(|p| p.name == name) {
                self.granted = match value.as_str() {
                    "granted" => Some(true),
                    "denied" => Some(false),
                    _ => {
                        self.error(format!("{span}: {name} takes granted or denied"));
                        None
                    }
                };
                return true;
            }
        }
        let armed = |word, reply, left: Option<u32>| Armed {
            word,
            at: step.span(),
            unmet: left.is_some(),
            reply,
            parts: None,
            left,
        };
        let failure = || step.failure_line().expect("a failure step");
        let mut retire = |prior: Option<Armed>| {
            if let Some(rule) = prior {
                self.active_answers -=
                    usize::from(matches!(rule.reply, Ok(Reply::Response { .. })));
                self.errors.extend(rule.unmet());
            }
        };
        let prior = match step {
            Step::AnswerEvents {
                resource, events, ..
            } => {
                self.arm_stream(resource, events);
                return true;
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Step::AnswerSocket {
                prefix,
                answer,
                span,
            } => {
                if let Err(why) = self.servers.arm(prefix, answer, *span) {
                    self.error(format!("{span}: answer socket {prefix:?}: {why}"));
                }
                return true;
            }
            Step::AnswerCall { source, body, span } => {
                let Some(Some((shape, capture))) = self.call_shapes.get(source) else {
                    self.error(format!("{span}: no ordinary source for {source}"));
                    return true;
                };
                let word = format!("answer call {source:?}");
                let reply = call_reply(shape, body).or_else(|why| {
                    if !capture {
                        return Err(why);
                    }
                    let value = crate::test_driver::screens::prepare(&self.fixtures, body, None)?;
                    call_reply(shape, &value.to_string())
                });
                let reply = match reply {
                    Ok(reply) => reply,
                    Err(why) => {
                        self.error(format!("{span}: {word}: {why}"));
                        return true;
                    }
                };
                let rule = armed(word, Ok(reply), None);
                self.calls.insert(plan_name(&self.renamed, source), rule)
            }
            Step::AnswerFetch {
                prefix,
                method,
                request,
                status,
                headers,
                body,
                parts,
                span,
            } => {
                if let Some(Err(why)) = request.as_deref().map(Body::parse) {
                    self.error(format!("{span}: answer fetch {prefix:?}: {why}"));
                    return true;
                }
                let assembled = match parts {
                    Some(events) => {
                        let mut out = Vec::new();
                        for (_, ev) in events {
                            if let contract_syntax::StreamEvent::Value(chunk) = ev {
                                out.extend_from_slice(chunk.as_bytes());
                            }
                        }
                        out
                    }
                    None => body.as_bytes().to_vec(),
                };
                let reply = Reply::Response {
                    status: *status,
                    headers: headers.clone(),
                    body: assembled,
                };
                let mut rule = armed(format!("answer fetch {prefix:?}"), Ok(reply), None);
                rule.parts = parts.clone();
                let request = request.clone().map(|text| (text.len(), text));
                let filters = self.fetch.filters(prefix);
                let filter = filters.entry((request, method.clone())).or_default();
                filter.rule.replace(rule)
            }
            Step::FailFetch {
                prefix,
                kind,
                times,
                ..
            } => {
                let kind = match kind {
                    None => FailureKind::Network,
                    Some(FetchWord::Timeout) => FailureKind::Timeout,
                    Some(FetchWord::Refused) => FailureKind::Refused,
                    Some(FetchWord::Status) => FailureKind::Status,
                    Some(FetchWord::Decode) => FailureKind::Decode,
                    Some(FetchWord::Unsent) => FailureKind::Unsent,
                };
                let rule = armed(failure(), Err(Failure::Fetch(kind)), *times);
                self.fetch.filter(prefix, &None).rule.replace(rule)
            }
            Step::FailCall {
                source,
                kind,
                times,
                ..
            } => {
                let reply = match kind {
                    CallFault::Kind(kind) => Err(Failure::Call(match kind {
                        CallWord::UnknownSource => CallFailureKind::UnknownSource,
                        CallWord::BadArguments => CallFailureKind::BadArguments,
                        CallWord::Unavailable => CallFailureKind::Unavailable,
                    })),
                    CallFault::Error(code) => {
                        let fault = exact_js_api::RuntimeFault::RuntimeError {
                            detail: format!("Error: {code}"),
                            source_code: Some(code.clone()),
                        };
                        Ok(Reply::Called(Err(fault.to_call_failure(source))))
                    }
                };
                let rule = armed(failure(), reply, Some(*times));
                self.calls.insert(plan_name(&self.renamed, source), rule)
            }
            Step::FailSecret { name, span } => {
                if let Some(prior) = self.secret_faults.insert(name.clone(), *span) {
                    self.errors.push(secret_unmet(name, prior));
                }
                return true;
            }
            Step::PassFetch { prefix, .. } => {
                for filter in self.fetch.filters(prefix).values_mut() {
                    retire(filter.rule.take());
                }
                return true;
            }
            _ => return false,
        };
        retire(prior);
        self.active_answers += usize::from(matches!(step, Step::AnswerFetch { .. }));
        #[cfg(test)]
        self.counts.arm();
        true
    }

    pub fn defers(&mut self, selector: ReplySelector, span: Span) {
        self.idle_defers.push((selector, span));
    }

    pub fn held_replies(&mut self, met: Vec<ReplySelector>) {
        for selector in met {
            // An earlier deferral with this selector has ended.
            let latest = self.idle_defers.iter().rposition(|(s, _)| *s == selector);
            if let Some(index) = latest {
                self.idle_defers.remove(index);
            }
        }
    }

    pub fn observe_fetch(&mut self, work: &Work<CapabilityInfo>) {
        self.fetch.release(work);
    }

    fn default_call(&mut self, source: &str) -> Result<Option<Reply>, String> {
        let permission = self.permission.as_ref().zip(self.granted);
        if let Some((permission, granted, fails)) = permission.and_then(|(p, granted)| {
            let (_, fails) = p.calls.iter().find(|(name, _)| name == source)?;
            Some((p, granted, *fails))
        }) {
            let answer = if granted || !fails {
                Ok(exact_plan::Value::Unit.to_bytes())
            } else {
                Err(CallFailure::new(
                    CallFailureKind::Unavailable,
                    permission.denial,
                ))
            };
            return Ok(Some(Reply::Called(answer)));
        }
        if let Some(shape) = self.clipboard_reads.get(source) {
            let text = self.copied.as_deref().filter(|text| !text.is_empty());
            let json = serde_json::json!({ "text": text }).to_string();
            return call_reply(shape, &json).map(Some);
        }
        let Some(reply) = self.accounts.get(source) else {
            return Ok(None);
        };
        let reply = match source {
            "exactAccount" if self.secrets.signed_in()? => self.signed_in.as_ref().unwrap_or(reply),
            _ => reply,
        };
        Ok(Some(reply.clone()))
    }

    /// `before data` records a held response on delivery. A refused fault stays armed.
    pub fn deliver(
        &mut self,
        release: Release<'_>,
        ticket: Ticket,
        door: impl FnOnce(Reply, bool) -> Result<Option<Work<CapabilityInfo>>, String>,
    ) -> bool {
        #[cfg(test)]
        if self.counts.seed {
            let _ = self.lookup(release);
        }
        let pictures =
            matches!(release, Release::Fetch(work) if self.pictures.contains(&work.target))
                .then(|| self.root.clone());
        let browser = self.browser;
        let Some((armed, name)) = self.lookup(release) else {
            let source = match release {
                Release::Call(source) => source,
                Release::Fetch(work) => {
                    if self.calling_tool || self.active_answers > 0 {
                        self.missing_reply(work);
                    }
                    return false;
                }
            };
            match self.default_call(source) {
                Ok(Some(reply)) => {
                    if let Err(why) = door(reply, false) {
                        self.error(why);
                    }
                }
                Ok(None) if self.modules.iter().any(|name| name == source) => {
                    let failure = self.missing_module(source);
                    let _ = door(Reply::Called(Err(failure)), false);
                }
                Ok(None) => return false,
                Err(why) => self.error(why),
            }
            return true;
        };
        let mut reply = armed.reply(name);
        if let Some(root) = &pictures {
            if let Err(why) = picture_reply(root, browser, &mut reply) {
                let refusal = format!("{}: {why}", armed.word);
                self.error(refusal);
                return true;
            }
        }
        match door(reply.clone(), true) {
            Ok(work) => {
                // Reserve a counted fault once, even if delivery waits for the last input.
                armed.accept();
                let at = armed.at;
                self.answers.insert(ticket, at);
                if let Some(work) = work {
                    self.hits.push(Hit { work, reply });
                }
            }
            Err(why) => {
                let refusal = format!("{}: {why}", armed.word);
                self.error(refusal);
            }
        }
        true
    }

    fn lookup<'a>(&mut self, release: Release<'a>) -> Option<(&mut Armed, &'a str)> {
        #[cfg(test)]
        self.counts.lookup();
        match release {
            Release::Fetch(work) => Some((self.fetch.release(work)?, &work.url)),
            Release::Call(name) => Some((self.calls.get_mut(name).filter(|a| a.live())?, name)),
        }
    }

    pub fn unmet(&self) -> Vec<(Span, String)> {
        let filters = self.fetch.entries.iter().flat_map(BTreeMap::values);
        let fetches = filters.filter_map(|filter| filter.rule.as_ref());
        let rules = fetches.chain(self.calls.values());
        let idle = self.idle_defers.iter().map(|(selector, span)| {
            let word = selector_word(selector);
            let fix = match selector {
                ReplySelector::Fetch(..) => "Check its prefix and method, and put it before the request. For a request made at launch, start the test with `before data`.",
                ReplySelector::Call(_) => "Put it before the step that makes the call. A call that app.ts makes itself is not held.",
            };
            let why = format!("line {}: `defer {word}` held no reply. {fix}", span.line);
            (*span, why)
        });
        let secrets = self
            .secret_faults
            .iter()
            .map(|(name, span)| secret_unmet(name, *span));
        let mut out: Vec<_> = rules
            .filter_map(Armed::unmet)
            .chain(idle)
            .chain(secrets)
            .collect();
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        out.extend(self.servers.unmet());
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }
}

/// Give the picture that the body of `reply` names by its path in the app: to a page its bytes, and
/// to the engine what a host answers once it holds them. Any other body is no picture.
fn picture_reply(root: &Path, browser: bool, reply: &mut Reply) -> Result<(), String> {
    let Reply::Response {
        status: 200..=299,
        headers,
        body,
    } = reply
    else {
        return Ok(());
    };
    let path = std::str::from_utf8(body).unwrap_or_default();
    let packaged = path.starts_with("assets/") && !path.split('/').any(|part| part == "..");
    if packaged {
        let bytes = std::fs::read(root.join(path)).map_err(|why| format!("{path}: {why}"))?;
        use imagesize::ImageType::{Gif, Jpeg, Png, Webp};
        let known = matches!(imagesize::image_type(&bytes), Ok(Png | Jpeg | Gif | Webp));
        let size = (known.then(|| imagesize::blob_size(&bytes).ok()).flatten())
            .ok_or_else(|| format!("{path}: Use a PNG, JPEG, GIF or WebP file."))?;
        if browser {
            headers.retain(|(name, _)| name != "content-type");
            *body = bytes;
        } else {
            let (width, height) = (size.width, size.height);
            let image = serde_json::json!({"src": path, "width": width, "height": height});
            *body = image.to_string().into_bytes();
        }
    } else if !browser {
        *reply = Reply::Failed {
            kind: FailureKind::Decode,
            message: "the reply is no picture".into(),
        };
    }
    Ok(())
}

fn secret_unmet(name: &str, span: Span) -> (Span, String) {
    let why = format!(
        "line {}: `fail secret {name:?} as unavailable` matched no operation",
        span.line
    );
    (span, why)
}

/// The store that the app's `exact:secrets` import or its Rust data source reaches in a
/// hostless test. A `fail secret`
/// fails the next operation on its name and leaves the value as it is. The verifier's walk
/// has no table: it asks for each call once, so its store is always empty and keeps no write.
pub(crate) struct KeptSecrets(pub(crate) Option<Faults>);

impl KeptSecrets {
    fn table(
        &self,
        name: &str,
        write: Option<&str>,
    ) -> Result<Option<std::sync::MutexGuard<'_, Table>>, String> {
        let Some(faults) = &self.0 else {
            return Ok(None);
        };
        let mut table = faults.lock();
        // Check the report against the value even if the store refuses this write.
        if let Some(value) = write {
            table.secrets.disclosure.record(name, value);
        }
        if table.secret_faults.remove(name).is_some() {
            return Err(format!("`fail secret {name:?}` failed this operation"));
        }
        Ok(Some(table))
    }
}

impl exact_service_secrets::SecretStore for KeptSecrets {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        let Some(mut table) = self.table(name, None)? else {
            return Ok(None);
        };
        let value = table.secrets.read(name);
        // The report looks for the newest values of a name, and a value in use is one of them.
        if let Some(value) = &value {
            table.secrets.disclosure.record(name, value);
        }
        Ok(value)
    }

    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String> {
        let table = self.table(name, value)?;
        Ok(table.is_none_or(|mut t| t.secrets.write(name, seen, value)))
    }
}

impl Table {
    /// Returns the per-test temporary folder shared across reloads, creating it on first use.
    pub(crate) fn temp_dir(&mut self) -> Result<PathBuf, String> {
        let dir = match &self.files {
            Some(existing) => existing.path().to_path_buf(),
            None => {
                let created = tempfile::tempdir().map_err(|e| e.to_string())?;
                let path = created.path().to_path_buf();
                self.files = Some(created);
                path
            }
        };
        Ok(dir)
    }
}

/// What the Rust data source of `app` may ask for in a hostless test: its secrets, and files in a
/// folder that ends with the test. The verifier's walk has a folder of its own.
pub(crate) fn served(app: &Path, faults: Option<&Faults>) -> Files {
    let secrets = KeptSecrets(faults.cloned());
    let (app, faults, mut own) = (app.to_owned(), faults.cloned(), None);
    Files::new(Box::new(secrets), move || {
        let mut table = faults.as_ref().map(Faults::lock);
        let kept = table.as_mut().map_or(&mut own, |table| &mut table.files);
        let folder = match kept {
            Some(folder) => folder,
            none => none.insert(tempfile::tempdir().map_err(|e| e.to_string())?),
        };
        let below = |name| folder.path().join(name);
        Ok(Folders {
            grants: contract::data_grants(&app)?,
            data: below("data"),
            cache: below("cache"),
            tmp: below("tmp"),
        })
    })
}

impl exact_engine_carrier::SourceHost for KeptSecrets {
    fn give(&mut self, need: Need) -> Given {
        use exact_service_secrets::SecretStore;
        let given = match need {
            Need::Read(names) => names
                .into_iter()
                .filter_map(|name| Some(self.read(&name).transpose()?.map(|value| (name, value))))
                .collect::<Result<_, _>>()
                .map(Given::Secrets),
            Need::Keep(writes) => writes
                .iter()
                .try_for_each(|(name, value)| self.write(name, None, value.as_deref()).map(drop))
                .map(|()| Given::Kept),
            Need::Storage(_) => return Nothing.give(need),
        };
        given.unwrap_or_else(Given::Refused)
    }
}

#[cfg(test)]
#[path = "test_faults_tests.rs"]
mod tests;
