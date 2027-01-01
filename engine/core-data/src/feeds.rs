//! When a resource over a `live` source is asked again, and what is on screen meanwhile
//! (LLP 1016.004).
use super::*;

/// From an answer that changed nothing to the next ask.
const UNCHANGED_MS: f64 = 1000.;
/// From an answer that changed something to the next ask.
const CHANGED_MS: f64 = 250.;
/// From the first failure in a row to the next ask. Each later one doubles it.
const RETRY_MS: f64 = 1000.;
const RETRY_MAX_MS: f64 = 30_000.;
/// What `Prefer: wait=7` asks for (RFC 7240 4.3). The shortest limit of a host is 10 s.
pub const WAIT: &str = "wait=7";
/// The least that a source's own `timeout` allows a held ask.
#[cfg(exact_timeouts)]
pub const LIMIT_MS: u32 = 10_000;
/// The same answer, at least this long in coming, was held. The next ask follows at once.
const HELD_MS: f64 = 3500.;
/// How long a held ask is out, at least, before a settled write replaces it.
const REPLACED_MS: f64 = 1000.;
/// The reads that one server holds at a time. iOS gives an HTTP/1.1 host four connections,
/// and the other two are for writes and the reads that are not held.
const HOLDS: usize = 2;
/// The same over HTTP/2 or 3, whose requests share a connection: half of the 100 streams that
/// RFC 9113 6.5.2 recommends a server to allow at least, so other requests find one free.
const SHARED_HOLDS: usize = 50;

/// The bytes of an answer and its `ETag`.
pub type Tagged<'a> = (&'a [u8], Option<&'a str>);

/// What an ask came back with.
pub enum Heard<'a> {
    /// An answer and whether it changed the resource. A 304 or 412 brings no bytes.
    Answer(bool, Option<Tagged<'a>>),
    /// A failure the next ask may not meet.
    Retry,
    /// A refusal the same request would meet again.
    Stop,
}

/// What a reply is before it is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hearing {
    /// The answer to an ask the screen waits for.
    Open,
    /// The answer to an ask nobody sees.
    Quiet,
    /// The bytes already on screen.
    Unchanged,
    /// The answer to an ask that a return to the screen replaced.
    Superseded,
    /// The reply to an ask that a write settled during, or that a server refused to hold.
    Stale,
}

/// A selected HTTPS origin, as the browser compares it. Ignore the path and default port.
#[cfg(exact_servers)]
fn origin(url: &str) -> (alloc::borrow::Cow<'_, str>, Option<u16>) {
    use alloc::borrow::Cow;
    use core::net::Ipv6Addr;
    let origin = exact_plan::address_origin(url);
    let (host, port) = origin
        .rsplit_once(':')
        .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)))
        .unwrap_or((origin, 443));
    let ipv6 = host
        .strip_prefix("https://[")
        .and_then(|s| s.strip_suffix(']'));
    let name = match ipv6.and_then(|s| s.parse::<Ipv6Addr>().ok()) {
        Some(ip) => Cow::Owned(format!("https://[{ip}]")),
        None if host.bytes().any(|b| b.is_ascii_uppercase()) => {
            Cow::Owned(host.to_ascii_lowercase())
        }
        None => Cow::Borrowed(host),
    };
    (name, (port != 443).then_some(port))
}

#[cfg(exact_servers)]
fn selected<'a>(plan: &Plan, row: &FetchesRow, args: Option<&'a [Value]>) -> Option<&'a str> {
    let server = plan.fetch_server(row)?;
    plan.server_value(row, server, args?)
}

/// The last answer tells us which server accepted or refused a hold. An invalid edit
/// replaces the arguments of the ask without reaching a server.
#[cfg(exact_servers)]
pub(super) fn changed_server(plan: &Plan, resource: &Resource, question: &Question) -> bool {
    let Question::Ask {
        work: Work::Http(work),
        ..
    } = question
    else {
        return false;
    };
    let Some((row, _)) = &resource.fetch else {
        return false;
    };
    plan.str(row.origin) == Plan::ANY_HTTPS_ORIGIN
        && plan.is_live(row.source)
        && selected(plan, row, resource.held.answered.as_deref())
            .is_none_or(|old| origin(old) != origin(&work.request.url))
}

pub(super) fn same_server(plan: &Plan, resources: &[Resource], a: usize, b: usize) -> bool {
    let fetch = |i: usize| resources[i].fetch.as_ref().map(|(row, _)| row);
    #[cfg(exact_servers)]
    {
        let server =
            |i| fetch(i).and_then(|row| selected(plan, row, resources[i].held.asked.as_deref()));
        let (left, right) = (server(a), server(b));
        if left.is_some() || right.is_some() {
            let fixed = |i| fetch(i).map(|row| plan.str(row.origin));
            return left.or_else(|| fixed(a)).map(origin) == right.or_else(|| fixed(b)).map(origin);
        }
    }
    #[cfg(not(exact_servers))]
    let _ = plan;
    fetch(a).map(|row| row.origin) == fetch(b).map(|row| row.origin)
}

/// The outstanding ask is the resource's `held.active`. With `due` also set, a newer ask
/// replaces it, and its answer is dropped.
#[derive(Default)]
struct Feed {
    resource: usize,
    due: Option<f64>,
    /// The outstanding ask is one the screen shows as pending.
    open: bool,
    /// A write settled while the outstanding ask was out.
    stale: bool,
    /// The bytes of the answer on screen; none after a failure showed.
    body: Option<Box<[u8]>>,
    /// The `ETag` of the answer on screen without its `W/`, until an ask fails.
    tag: Option<Box<str>>,
    /// When the feed's own ask went out.
    asked: f64,
    /// The server may hold the outstanding ask.
    held: bool,
    /// The last ask was a held one that failed.
    lost: bool,
    /// Whether the server has answered a held ask. False once only a plain ask got an answer.
    holds: Option<bool>,
    /// The last reply came over HTTP/2 or 3.
    shared: bool,
    failures: u32,
}

#[derive(Default)]
pub(super) struct Feeds {
    rows: Vec<Feed>,
    hidden: bool,
    focused: bool,
}

impl Feeds {
    pub fn register(&mut self, resource: usize) {
        self.rows.push(Feed {
            resource,
            ..Default::default()
        });
    }

    fn row(&mut self, resource: usize) -> Option<&mut Feed> {
        self.rows.iter_mut().find(|row| row.resource == resource)
    }

    pub fn due(&self) -> Option<(f64, Due)> {
        (self.rows.iter().filter(|_| !self.hidden))
            .filter_map(|row| {
                let replaced = (row.held && row.stale).then_some(row.asked + REPLACED_MS);
                Some((row.due.or(replaced)?, Due::Feed(row.resource)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    /// Settlement asked, answered or closed the resource. That replaces what the feed held.
    pub fn settled(&mut self, change: &PreparedQuestion, now: f64) {
        let Some(row) = self.row(change.index) else {
            return;
        };
        let question = &change.question;
        row.open = question.pending();
        #[cfg(exact_servers)]
        if change.changed_server {
            (row.holds, row.lost, row.shared) = (None, false, false);
        }
        if !matches!(question, Question::Reuse { .. }) {
            // A compiled answer is as old as the build.
            row.due = matches!(question, Question::Baked { .. }).then_some(now);
            (row.stale, row.held) = (false, false);
            (row.body, row.tag) = (None, None);
            row.failures = 0;
        }
    }

    /// The tag to send with the next ask of `resource`, if its `server` may hold that ask.
    pub fn tag(&self, resource: usize, server: impl Fn(usize) -> bool) -> Option<&str> {
        let held = |row: &&Feed| row.held && row.resource != resource && server(row.resource);
        let row = self.rows.iter().find(|row| row.resource == resource)?;
        let most = if row.shared { SHARED_HOLDS } else { HOLDS };
        (row.tag.as_deref()).filter(|_| {
            !row.lost && row.holds != Some(false) && self.rows.iter().filter(held).count() < most
        })
    }

    /// The feed's own ask went out.
    pub fn asked(&mut self, resource: usize, held: bool, now: f64) {
        if let Some(row) = self.row(resource) {
            (row.due, row.stale) = (None, false);
            (row.asked, row.held) = (now, held);
        }
    }

    /// Cancel a held read or one that the page has yet to send, including
    /// a resource whose condition first became true in the background.
    pub fn held(&self, queued: impl Fn(usize) -> bool) -> Option<usize> {
        self.hidden.then_some(())?;
        self.rows
            .iter()
            .find(|row| row.held || queued(row.resource))
            .map(|row| row.resource)
    }

    /// The held ask of `resource` was cancelled.
    pub fn let_go(&mut self, resource: usize, now: f64) {
        if let Some(row) = self.row(resource) {
            (row.due, row.held) = (Some(now), false);
        }
    }

    /// What a reply to the outstanding ask of `resource` is; none when it is not live. `same`
    /// is a status that says the condition of a held ask met the answer on screen.
    pub fn hearing(&self, resource: usize, answer: Option<Tagged>, same: bool) -> Option<Hearing> {
        let row = self.rows.iter().find(|row| row.resource == resource)?;
        let (body, tag) = answer.unzip();
        let same = row.held && same || tag.flatten().is_some() && tag == Some(row.tag.as_deref());
        Some(if row.due.is_some() {
            Hearing::Superseded
        } else if row.stale || row.held && !same && body.is_none() {
            Hearing::Stale
        } else if row.open {
            Hearing::Open
        } else if same || body.is_some() && row.body.as_deref() == body {
            Hearing::Unchanged
        } else {
            Hearing::Quiet
        })
    }

    /// Whether the reply to a quiet ask stays unseen: the answer already on screen, or the
    /// first failure in a row.
    pub fn hides(&self, resource: usize, same: bool) -> bool {
        (self.rows.iter()).any(|row| {
            let unseen = same && row.body.is_some() || !same && row.failures == 0;
            row.resource == resource && !row.open && unseen
        })
    }

    /// The reply to the outstanding ask of `resource`, `shared` when it came over HTTP/2 or 3.
    pub fn heard(&mut self, resource: usize, heard: Heard<'_>, shared: bool, now: f64) {
        let Some(row) = self.row(resource) else {
            return;
        };
        row.shared = shared;
        let held = core::mem::take(&mut row.held);
        let out = if held { now - row.asked } else { 0. };
        // A server can refuse the headers of a held ask. The plain ask that follows tells
        // that from a lost connection.
        let lost = core::mem::replace(&mut row.lost, held && !matches!(heard, Heard::Answer(..)));
        if matches!(heard, Heard::Answer(..)) && (held || lost && row.holds.is_none()) {
            row.holds = Some(held);
        }
        let refused = row.lost && matches!(heard, Heard::Stop);
        if core::mem::take(&mut row.stale) && !matches!(heard, Heard::Retry) || refused {
            (row.due, row.failures) = (Some(now), 0);
            return;
        }
        let open = core::mem::take(&mut row.open);
        let wait = match heard {
            Heard::Answer(changed, answer) => {
                row.failures = 0;
                // An answer with the tag of the one on screen may have another body.
                let new = |a: &Tagged| a.1.is_none() || a.1 != row.tag.as_deref();
                if let Some((body, tag)) = answer.filter(new) {
                    if row.body.as_deref() != Some(body) {
                        row.body = Some(body.into());
                    }
                    row.tag = tag.map(Into::into);
                }
                // The first answer to an open ask is news to the screen, not to the server.
                let (wait, held) = if changed && !open {
                    (CHANGED_MS, CHANGED_MS)
                } else {
                    (UNCHANGED_MS, HELD_MS)
                };
                Some(if out < held { wait } else { 0. })
            }
            Heard::Retry => {
                let doubled = RETRY_MS * f64::from(1u32 << row.failures.min(5));
                row.failures += 1;
                row.tag = None;
                if row.failures > 1 {
                    row.body = None;
                }
                Some(doubled.min(RETRY_MAX_MS))
            }
            Heard::Stop => {
                (row.body, row.tag) = (None, None);
                None
            }
        };
        row.due = wait.map(|wait| now + wait);
    }

    /// A write started or settled. Every answer still out may predate one that settled. A
    /// read that waits after a failure keeps waiting.
    pub fn wrote(&mut self, settled: bool, active: impl Fn(usize) -> bool, now: f64) {
        // An ask made as a write starts would likely be out when it settles.
        let next = if settled { now } else { now + UNCHANGED_MS };
        for row in &mut self.rows {
            if active(row.resource) {
                row.stale |= settled;
            } else if row.failures == 0 && row.due.is_some() {
                row.due = Some(next);
            }
        }
    }

    /// Stop asking while nothing is on screen, and ask at once on return. Answers whether
    /// the next deadline moved.
    pub fn set_hidden(&mut self, hidden: bool, active: impl Fn(usize) -> bool, now: f64) -> bool {
        if self.rows.is_empty() || core::mem::replace(&mut self.hidden, hidden) == hidden {
            return false;
        }
        self.wake(
            |row| !hidden && (row.due.is_some() || !row.open && active(row.resource)),
            now,
        );
        true
    }

    /// Ask at once for what waits longer than after a first failure when the window gets the
    /// focus. Answers whether the next deadline moved.
    pub fn set_focused(&mut self, focused: bool, now: f64) -> bool {
        let back = !core::mem::replace(&mut self.focused, focused) && focused;
        back && self.wake(|row| row.failures > 1 && row.due.is_some(), now)
    }

    /// A resource, live or not, was answered. What waits as in `set_focused` for the same
    /// `server` asks at once. A quiet ask that follows an answer comes every second, so it
    /// says nothing new about a neighbour that fails.
    pub fn answered(&mut self, resource: usize, server: impl Fn(usize) -> bool, now: f64) {
        if (self.row(resource)).is_none_or(|row| row.open || row.failures > 0) {
            let waits = |row: &Feed| row.failures > 1 && row.due.is_some();
            self.wake(|row| waits(row) && server(row.resource), now);
        }
    }

    /// Ask at once for the rows `which` picks, and start their waits again.
    fn wake(&mut self, which: impl Fn(&Feed) -> bool, now: f64) -> bool {
        let mut woke = false;
        for row in self.rows.iter_mut().filter(|row| which(row)) {
            (row.due, row.failures) = (Some(now), 0);
            woke = true;
        }
        woke
    }
}
