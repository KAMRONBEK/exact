//! Single-hop transport and bounded, concurrent reads for a request document.
use super::{io, public, Answer, Instant, Read, Reply, Request, Resolve};
use exact_core_engine::{Capability, CoreEngine, HttpOwner};
use exact_engine_api::{FailureKind, Work};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Limits {
    pub requests: usize,
    pub waves: usize,
    pub reply_bytes: usize,
    pub total_bytes: usize,
    pub fetch_timeout: Duration,
    pub render_timeout: Duration,
}

/// Fetch exactly this GET, without cookies, credentials or automatic redirects.
/// Apply the deadline to connection setup and each blocking read.
pub struct Get<'a> {
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub deadline: Instant,
    pub resource: &'a str,
}

pub struct Upstream<R> {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: R,
}

pub(super) struct Budget<'a> {
    /// How the host answers a public source.
    pub(super) resolve: Option<&'a Resolve<'a>>,
    limits: Limits,
    bytes: AtomicUsize,
    now: &'a (dyn Fn() -> Instant + Sync),
    end: Instant,
}

fn timeout() -> Answer {
    Answer::error(504, "The request deadline expired")
}

impl<'a> Budget<'a> {
    pub(super) fn new(limits: Limits, now: &'a (dyn Fn() -> Instant + Sync)) -> Self {
        let start = now();
        Self {
            resolve: None,
            limits,
            now,
            bytes: AtomicUsize::new(limits.total_bytes),
            end: start.checked_add(limits.render_timeout).unwrap_or(start),
        }
    }

    pub(super) fn check(&self) -> Result<(), Answer> {
        if (self.now)() >= self.end {
            Err(timeout())
        } else {
            Ok(())
        }
    }

    pub(super) fn wave<R: Read>(
        &mut self,
        engine: &CoreEngine,
        work: &[Request],
        fetch: &(impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync),
    ) -> Result<Vec<Reply>, Answer> {
        self.check()?;
        self.limits.waves = self
            .limits
            .waves
            .checked_sub(1)
            .ok_or_else(|| Answer::error(502, "Read wave limit exceeded"))?;
        let sends: Vec<_> = work.iter().map(|request| request.finite(engine)).collect();
        self.limits.requests = self
            .limits
            .requests
            .checked_sub(sends.iter().filter(|sends| **sends).count())
            .ok_or_else(|| Answer::error(502, "Read request limit exceeded"))?;
        for request in work {
            if let Request::Get(get) = request {
                validate(engine, get)?;
            }
        }
        let resolve = self.resolve;
        let start = (self.now)();
        let deadline = self.end.min(
            start
                .checked_add(self.limits.fetch_timeout)
                .unwrap_or(self.end),
        );
        let plan = engine.plan();
        let send = |request: &Request, sends: bool| {
            if !sends {
                return Ok(not_finite(request));
            }
            if (self.now)() >= deadline {
                return self.expired(request);
            }
            let reply = match request {
                Request::Get(work) => match fetch(Get {
                    url: &work.url,
                    headers: &work.headers,
                    resource: &work.target,
                    deadline,
                }) {
                    Ok(response) => self.read(request, response, deadline)?,
                    Err(error) => failure(error),
                },
                Request::Ask(asked) => {
                    let resolve = resolve.expect("a host that answers public sources");
                    match asked.answer(plan, resolve, deadline) {
                        Ok(text) => {
                            let response = Upstream {
                                status: 200,
                                headers: Vec::new(),
                                body: text.as_bytes(),
                            };
                            self.read(request, response, deadline)?
                        }
                        Err(error) => Reply::Called(Err(error)),
                    }
                }
            };
            if (self.now)() >= deadline {
                return self.expired(request);
            }
            Ok(reply)
        };
        if let [request] = work {
            return Ok(vec![send(request, sends[0])?]);
        }
        std::thread::scope(|scope| {
            let send = &send;
            let jobs = work
                .iter()
                .zip(&sends)
                .map(|(request, &sends)| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || send(request, sends))
                        .map_err(|e| Answer::refused(e.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| Answer::refused("The host stopped while it answered a read"))?
                })
                .collect()
        })
    }

    fn expired(&self, request: &Request) -> Result<Reply, Answer> {
        self.check()?;
        let error = io::Error::from(io::ErrorKind::TimedOut);
        Ok(match request {
            Request::Get(_) => failure(error),
            Request::Ask(_) => Reply::Called(Err(public::failure("timeout", error.to_string()))),
        })
    }

    fn read(
        &self,
        request: &Request,
        mut response: Upstream<impl Read>,
        deadline: Instant,
    ) -> Result<Reply, Answer> {
        let mut body = Vec::new();
        let mut buffer = [0; 8192];
        loop {
            if (self.now)() >= deadline {
                return self.expired(request);
            }
            let left =
                (self.limits.reply_bytes - body.len()).min(self.bytes.load(Ordering::Relaxed));
            let size = buffer.len().min(left.saturating_add(1));
            let count = match response.body.read(&mut buffer[..size]) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Ok(failure(error)),
            };
            if count > left
                || self
                    .bytes
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |bytes| {
                        bytes.checked_sub(count)
                    })
                    .is_err()
            {
                return Err(Answer::error(502, "Upstream body byte limit exceeded"));
            }
            body.extend_from_slice(&buffer[..count]);
        }
        Ok(Reply::Response {
            status: response.status,
            headers: response.headers,
            body,
        })
    }
}

/// The browser gives this read the same code from [`sent`](super::interactive::sent).
fn not_finite(request: &Request) -> Reply {
    let message = "a source argument is not a finite number".to_owned();
    match request {
        Request::Get(_) => Reply::Failed {
            kind: FailureKind::Decode,
            message,
        },
        Request::Ask(_) => Reply::Called(Err(public::failure("error", message))),
    }
}

fn failure(error: io::Error) -> Reply {
    let kind = if error.kind() == io::ErrorKind::TimedOut {
        FailureKind::Timeout
    } else {
        FailureKind::Network
    };
    Reply::Failed {
        kind,
        message: error.to_string(),
    }
}

fn validate(engine: &CoreEngine, request: &Work<Capability>) -> Result<(), Answer> {
    let plan = engine.plan();
    let fetch = match engine.http_owner(&request.capability) {
        Some(HttpOwner::Resource(source)) => plan.fetch_named(source),
        _ => None,
    }
    .ok_or_else(|| Answer::refused("Use a declared HTTP resource"))?;
    let url = url::Url::parse(&request.url).map_err(|e| Answer::refused(e.to_string()))?;
    if request.method != "GET" || !request.body.is_empty() {
        return Err(Answer::refused("Use a GET without a body"));
    }
    // The compiler normalizes host case and default ports. The path and
    // query must already be encoded exactly as the transport will send them.
    let origin = plan.str(fetch.origin);
    let tail = request
        .url
        .split_once("://")
        .map(|(_, rest)| &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..]);
    if !matches!(url.scheme(), "https" | "http")
        || url.origin().ascii_serialization() != origin
        || contract_types::normalize_http_origin(&request.url).as_deref() != Ok(origin)
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || tail != Some(&url[url::Position::BeforePath..])
        || request.headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("host")
                || name.contains(['\r', '\n'])
                || value.contains(['\r', '\n'])
        })
    {
        return Err(Answer::refused(
            "Use the declared origin and an encoded GET destination",
        ));
    }
    Ok(())
}
