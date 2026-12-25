//! Test-only selectors and the typed replies they deliver to the session.
use contract_syntax::{
    CallFailure as CallFault, CallFailureKind as CallWord, FetchAssertion, FetchCheck,
    FetchFailure as FetchWord, Span, Step,
};
use exact_engine_api::{
    CallFailure, CallFailureKind, CapabilityInfo, FailureKind, Reply, Ticket, Work,
};
use exact_js_value::Shape;
use exact_session_api::FetchSelector;
use std::collections::{BTreeMap, BTreeSet, HashMap};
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
    unmet: Option<Span>,
    reply: Result<Reply, Failure>,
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
        self.unmet = None;
    }

    fn unmet(&self) -> Option<(Span, String)> {
        let span = self.unmet?;
        let why = format!("line {}: `{}` matched no release", span.line, self.word);
        Some((span, why))
    }
}

#[derive(Default)]
struct Filter {
    rule: Option<Armed>,
    releases: u64,
    headers: BTreeMap<String, bool>,
}

/// Fixture changes leave the observations at each prefix intact.
#[derive(Default)]
struct Prefixes {
    edges: HashMap<(usize, u8), usize>,
    entries: Vec<BTreeMap<Option<String>, Filter>>,
}

impl Prefixes {
    fn filters(&mut self, prefix: &str) -> &mut BTreeMap<Option<String>, Filter> {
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
        self.filters(prefix).entry(method.clone()).or_default()
    }

    /// Every matching filter counts the release. Only the most specific live rule replies.
    fn release(&mut self, work: &Work<CapabilityInfo>) -> Option<&mut Armed> {
        let mut node = 0;
        let mut best = None;
        let header_names = || work.headers.iter().map(|(name, _)| name);
        for byte in work.url.bytes() {
            let Some(&next) = self.edges.get(&(node, byte)) else {
                break;
            };
            node = next;
            // The wildcard sorts before a method at the same prefix.
            for (index, (key, filter)) in self.entries[node].iter_mut().enumerate() {
                if key.as_ref().is_some_and(|m| m != &work.method) {
                    continue;
                }
                filter.releases += 1;
                for (name, present) in &mut filter.headers {
                    *present = header_names().any(|key| key.eq_ignore_ascii_case(name));
                }
                if filter.rule.as_ref().is_some_and(Armed::live) {
                    best = Some((node, index));
                }
            }
        }
        let (node, index) = best?;
        self.entries[node].values_mut().nth(index)?.rule.as_mut()
    }
}

fn call_reply(shape: &Shape, json: &str) -> Result<Reply, String> {
    let value = exact_js_value::from_json_text(json, shape)?;
    Ok(Reply::Called(Ok(value.to_bytes())))
}

fn account_sources(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = (&str, &exact_plan::SourcesRow, &'static str)> {
    plan.sources.iter().filter_map(|row| {
        let name = plan.str(row.name);
        let json = match name {
            "exactAccount" => r#"{"state":"signed-out","subject":"","error":""}"#,
            "exactSignIn" => {
                r#"{"ok":false,"code":"cancelled","message":"Offline test","retryable":false}"#
            }
            "exactSignOut" => r#"{"ok":true,"code":"","message":"","retryable":false}"#,
            _ => return None,
        };
        Some((name, row, json))
    })
}

/// Sign-in cannot leave the test process. An authored answer overrides the offline result.
pub fn offline_account(plan: &exact_plan::Plan) -> Result<HashMap<String, Reply>, String> {
    let mut replies = HashMap::new();
    for (name, row, json) in account_sources(plan) {
        let shape = Shape::from_plan(plan, row.ty)?;
        replies.insert(name.to_owned(), call_reply(&shape, json)?);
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

pub(super) fn local_modules(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ModulesRow> {
    plan.modules
        .iter()
        .filter(|m| !m.live && plan.str(m.package).starts_with("local/"))
}

/// The calls TypeScript can make while it answers a source.
pub(super) fn imported_modules(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ModulesRow> {
    plan.modules.iter().filter(|m| {
        m.send
            && !m.live
            && ["local/", "@exact/"]
                .iter()
                .any(|scope| plan.str(m.package).starts_with(scope))
    })
}

pub(super) fn local_stream(plan: &exact_plan::Plan, source: &str) -> bool {
    plan.module_named(source)
        .is_some_and(|m| m.live && !m.send && plan.str(m.package).starts_with("local/"))
}

pub(super) fn module_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = String> + '_ {
    local_modules(plan)
        .map(|m| plan.str(plan.source(m.source).name).to_owned())
        .chain(account_sources(plan).map(|(name, ..)| name.to_owned()))
}

#[derive(Clone, Default)]
pub(crate) struct Faults(Arc<Mutex<Table>>);

/// Unlike source fixtures, these replies belong to one engine launch. Only the
/// session thread can hold or release an answer against its live capabilities.
/// A key is a declared name. Each use of a component numbers its own slot, as in `saved#2`.
#[derive(Default)]
pub(crate) struct DeferredSends(BTreeMap<String, Vec<(CapabilityInfo, Reply)>>);

impl DeferredSends {
    pub fn defer(&mut self, slot: String) -> Result<(), String> {
        if self.0.contains_key(&slot) {
            return Err(format!(
                "Already deferring `{slot}`. Use `release send {slot}` first."
            ));
        }
        self.0.insert(slot, Vec::new());
        Ok(())
    }

    pub fn release(&mut self, slot: &str) -> Result<Vec<(CapabilityInfo, Reply)>, String> {
        let why = || format!("No deferral for `{slot}`. Use `defer send {slot}` before the send.");
        self.0.remove(slot).ok_or_else(why)
    }

    pub fn replies(&mut self, slot: &str) -> Option<&mut Vec<(CapabilityInfo, Reply)>> {
        self.0.get_mut(slot.split('#').next()?)
    }

    pub fn holds(&self, work: &Work<CapabilityInfo>) -> bool {
        self.0
            .get(work.target.split('#').next().unwrap_or_default())
            .is_some_and(|ready| ready.iter().any(|(cap, _)| cap == &work.capability))
    }

    pub fn retain_live(&mut self, live: &BTreeSet<Ticket>, mut retire: impl FnMut(Ticket, Reply)) {
        for ready in self.0.values_mut() {
            for (cap, reply) in ready.extract_if(.., |(cap, _)| !live.contains(&cap.ticket)) {
                retire(cap.ticket, reply);
            }
        }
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
pub(crate) type Held = Vec<(CapabilityInfo, Reply)>;

/// `prefix` and `method` as a test spells them after `defer fetch`.
pub(crate) fn fetch_word((prefix, method): &FetchSelector) -> String {
    match method {
        Some(m) => format!("fetch {prefix:?} method {m}"),
        None => format!("fetch {prefix:?}"),
    }
}

/// HTTP replies that belong to one engine launch, held under the selector that took them.
#[derive(Default)]
pub(crate) struct DeferredFetches {
    /// The flag is set once the deferral has held a reply.
    rules: BTreeMap<FetchSelector, (bool, Held)>,
    /// Selectors whose deferral took its first reply since `take_met`.
    met: Vec<FetchSelector>,
}

impl DeferredFetches {
    pub fn defer(&mut self, selector: FetchSelector) -> Result<(), String> {
        if self.rules.contains_key(&selector) {
            let word = fetch_word(&selector);
            return Err(format!(
                "Already deferring `{word}`. Use `release {word}` first."
            ));
        }
        self.rules.insert(selector, Default::default());
        Ok(())
    }

    /// The replies of the longest matching prefix. A method wins at the same prefix.
    pub fn matching(&mut self, work: &Work<CapabilityInfo>) -> Option<&mut Held> {
        let (selector, (met, held)) = self
            .rules
            .iter_mut()
            .filter(|((prefix, method), _)| {
                work.url.starts_with(prefix) && method.as_ref().is_none_or(|m| *m == work.method)
            })
            .max_by_key(|((prefix, method), _)| (prefix.len(), method.is_some()))?;
        if !std::mem::replace(met, true) {
            self.met.push(selector.clone());
        }
        Some(held)
    }

    pub fn release(
        &mut self,
        selector: &FetchSelector,
        times: Option<u32>,
    ) -> Result<Held, String> {
        let word = fetch_word(selector);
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

    pub fn retain_live(&mut self, live: &BTreeSet<Ticket>) {
        for (_, held) in self.rules.values_mut() {
            held.retain(|(cap, _)| live.contains(&cap.ticket));
        }
    }

    pub fn take_met(&mut self) -> Vec<FetchSelector> {
        std::mem::take(&mut self.met)
    }
}

#[derive(Default)]
pub(crate) struct Table {
    fetch: Prefixes,
    /// Each `defer fetch` that has held no reply. A reload drops its rule and keeps this.
    idle_defers: Vec<(FetchSelector, Span)>,
    pub streams: HashMap<String, crate::state::streams::Fixture>,
    /// While any response is armed, every live request needs a local reply.
    active_answers: usize,
    permission: Option<contract::test_permission::Permission>,
    call_shapes: HashMap<String, Option<Shape>>,
    granted: Option<bool>,
    accounts: HashMap<String, Reply>,
    signed_in: Option<Reply>,
    pub secrets: crate::test_driver::secrets::Secrets,
    pub secret_headers: BTreeMap<Ticket, String>,
    /// Requests this launch refused because the case's store lacks their secret.
    pub unsigned: BTreeSet<Ticket>,
    modules: Vec<String>,
    calls: HashMap<String, Armed>,
    /// Requests TypeScript made since the session last took them, in order.
    pub sent: Vec<Work<CapabilityInfo>>,
    /// The target and error of the last failed app call, until that target succeeds.
    pub failed_call: Option<(String, String)>,
    pub hits: Vec<Hit>,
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

    fn missing_module(&mut self, source: &str) -> CallFailure {
        let why = format!("No double for {source:?}. Add an answer call or fail call step.");
        self.error(why.clone());
        CallFailure::new(CallFailureKind::Unavailable, why)
    }

    /// Only the enclosing TypeScript call has an engine ticket to record in `hits`.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn local_reply(&mut self, source: &str) -> Result<Vec<u8>, CallFailure> {
        let Some((armed, name)) = self.lookup(Release::Call(source)) else {
            return Err(self.missing_module(source));
        };
        let Reply::Called(result) = armed.take(name) else {
            unreachable!("a call fixture always returns a call reply")
        };
        result
    }

    /// Reply to a request TypeScript made while it answered a call. The call waits for the
    /// reply, so a request with none always fails the test.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn send(&mut self, work: Work<CapabilityInfo>) -> Result<Reply, String> {
        self.sent.push(work.clone());
        let Some((armed, name)) = self.lookup(Release::Fetch(&work)) else {
            return Err(self.missing_reply(&work));
        };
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
        self.hits.push(Hit {
            work,
            reply: reply.clone(),
        });
        Ok(reply)
    }

    fn missing_reply(&mut self, work: &Work<CapabilityInfo>) -> String {
        let (method, url) = (&work.method, &work.url);
        let why = format!("No reply for {method} {url}. Add `answer fetch` or `fail fetch`.");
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
        let filter = &self.fetch.filters(prefix)[&assertion.method];
        let actual = filter.releases;
        let target = || fetch_word(&(prefix.clone(), assertion.method.clone()));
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

    pub fn prepare_calls(&mut self, plan: &exact_plan::Plan) -> Result<(), String> {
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
        self.accounts = offline_account(plan)?;
        self.secret_headers.clear();
        self.unsigned.clear();
        let mut sources = plan.sources.iter();
        if let Some(row) = sources.find(|row| plan.str(row.name) == "exactAccount") {
            if self.secrets.signed_in()? {
                let shape = Shape::from_plan(plan, row.ty)?;
                let json = r#"{"state":"signed-in","subject":"fixture","error":""}"#;
                self.signed_in = Some(call_reply(&shape, json)?);
            }
        }
        for (name, shape) in &mut self.call_shapes {
            let row = plan
                .sources
                .iter()
                .find(|s| plan.str(s.name) == name)
                .ok_or_else(|| format!("No source declared for {name}"))?;
            *shape = Some(Shape::from_plan(plan, row.ty)?);
        }
        Ok(())
    }

    pub fn arm(&mut self, step: &Step) -> bool {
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
            unmet: left.map(|_| step.span()),
            reply,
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
            Step::AnswerCall { source, body, span } => {
                let Some(Some(shape)) = self.call_shapes.get(source) else {
                    self.error(format!("{span}: no ordinary source for {source}"));
                    return true;
                };
                let word = format!("answer call {source:?}");
                let reply = match call_reply(shape, body) {
                    Ok(reply) => reply,
                    Err(why) => {
                        self.error(format!("{span}: {word}: {why}"));
                        return true;
                    }
                };
                let rule = armed(word, Ok(reply), None);
                self.calls.insert(source.clone(), rule)
            }
            Step::AnswerFetch {
                prefix,
                method,
                status,
                headers,
                body,
                ..
            } => {
                let reply = Reply::Response {
                    status: *status,
                    headers: headers.clone(),
                    body: body.as_bytes().to_vec(),
                };
                let rule = armed(format!("answer fetch {prefix:?}"), Ok(reply), None);
                self.fetch.filter(prefix, method).rule.replace(rule)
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
                self.calls.insert(source.clone(), rule)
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

    pub fn defers(&mut self, selector: FetchSelector, span: Span) {
        self.idle_defers.push((selector, span));
    }

    pub fn held_fetches(&mut self, met: Vec<FetchSelector>) {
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
        if let Some((permission, granted)) = self
            .permission
            .as_ref()
            .zip(self.granted)
            .filter(|(p, _)| p.source == source)
        {
            let answer = if granted {
                Ok(exact_plan::Value::Unit.to_bytes())
            } else {
                Err(CallFailure::new(
                    CallFailureKind::Unavailable,
                    permission.denial,
                ))
            };
            return Ok(Some(Reply::Called(answer)));
        }
        let Some(reply) = self.accounts.get(source) else {
            return Ok(None);
        };
        let reply = match source {
            "exactAccount" => self.signed_in.as_ref().unwrap_or(reply),
            "exactSignOut" => {
                self.secrets.sign_out()?;
                self.signed_in = None;
                reply
            }
            _ => reply,
        };
        Ok(Some(reply.clone()))
    }

    /// `before data` records a held response on delivery. A refused fault stays armed.
    pub fn deliver(
        &mut self,
        release: Release<'_>,
        door: impl FnOnce(Reply, bool) -> Result<Option<Work<CapabilityInfo>>, String>,
    ) -> bool {
        #[cfg(test)]
        if self.counts.seed {
            let _ = self.lookup(release);
        }
        let Some((armed, name)) = self.lookup(release) else {
            let source = match release {
                Release::Call(source) => source,
                Release::Fetch(work) => {
                    if self.active_answers > 0 {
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
        let reply = armed.reply(name);
        match door(reply.clone(), true) {
            Ok(work) => {
                // Reserve a counted fault once, even if delivery waits for the last input.
                armed.accept();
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
            let word = fetch_word(selector);
            let why = format!(
                "line {}: `defer {word}` held no reply. Check its prefix and method, and put it before the request. For a request made at launch, start the test with `before data`.",
                span.line
            );
            (*span, why)
        });
        let mut out: Vec<_> = rules.filter_map(Armed::unmet).chain(idle).collect();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }
}

#[cfg(test)]
#[path = "test_faults_tests.rs"]
mod tests;
