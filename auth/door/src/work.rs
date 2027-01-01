//! The engine's HTTP work as the door hands it out (LLP 1172.009 E5). Queued work stays
//! sealed: every declared header's credential is a handle only the door fills, and it fills
//! it in [`AccountDoor::dispatch`], under the live login and the app's grant, in the moment
//! the host's carrier sends it. Work held across a sign-out is refused there, unsent, and a
//! sign-out through any handle over the store, in any process, while its credentials are read
//! is seen as it is handed to the carrier. Nothing in it waits for the store's lease: while
//! another holder has it, the work is kept for a later pump. A failed credentialed request
//! reaches the engine
//! with a fixed sentence, never the carrier's text, which may quote the header it sent.
use crate::refresh::Resend;
use crate::windows::{Engines, Windows};
use crate::{headers, AccountDoor, DoorCapability, Unheld};
use exact_auth_oauth::AuthError;
use exact_engine_api::{Engine as _, FailureKind, Reply, Verdict, Work};
use exact_engine_origin::Capability;
use exact_secrets::{LeasedBackend, TypedBackend};
use exact_store_api::StoreDirectory;
use std::{cell::Cell, fmt};

/// One HTTP request the engine asked for, its credentials still sealed. Its `Debug` names
/// the request and its header names, never a header's value.
#[derive(Clone)]
pub struct DoorWork {
    pub(crate) capability: DoorCapability,
    pub(crate) work: Work<Capability>,
}

/// A body channel and its cancellation handle, handed off only for a final reply.
/// An empty chunk marks EOF. Disconnecting without it interrupts the read.
#[cfg(feature = "account-actor")]
pub type ActorBody = std::sync::mpsc::Sender<(std::sync::mpsc::Receiver<Vec<u8>>, Box<dyn Send>)>;

#[cfg(feature = "account-actor")]
#[derive(Clone, Debug)]
pub struct ActorFetch {
    pub peers: std::sync::Arc<[std::net::SocketAddr]>,
    pub stream: Option<ActorBody>,
    pub answer: std::sync::mpsc::Sender<Reply>,
    /// Held by the realm while it can still resume a shared promise.
    pub owner: std::sync::Weak<()>,
}

impl DoorWork {
    pub fn capability(&self) -> &DoorCapability {
        &self.capability
    }
    pub fn picture(&self) -> Option<&exact_core_engine::Picture> {
        self.engine_capability()?.picture.as_ref()
    }
    /// What names the request to the engine, unless a source of the origin made it.
    pub fn engine_capability(&self) -> Option<&exact_core_engine::Capability> {
        match &self.work.capability {
            Capability::Engine(cap) => Some(cap),
            Capability::Source(_) => None,
        }
    }
    #[cfg(feature = "account-actor")]
    pub fn actor_stream(&self) -> Option<ActorBody> {
        self.capability.fetch.as_ref()?.stream.clone()
    }
    #[cfg(feature = "account-actor")]
    pub fn actor_addresses(&self) -> Option<std::sync::Arc<[std::net::SocketAddr]>> {
        self.capability
            .fetch
            .as_ref()
            .map(|fetch| fetch.peers.clone())
    }
    #[cfg(feature = "account-actor")]
    pub fn actor_owner(&self) -> Option<(u64, std::sync::Weak<()>)> {
        let fetch = self.capability.fetch.as_ref()?;
        Some((self.capability.epoch?, fetch.owner.clone()))
    }
    pub fn method(&self) -> &str {
        &self.work.method
    }
    pub fn url(&self) -> &str {
        &self.work.url
    }
    /// The resource the request answers.
    pub fn target(&self) -> &str {
        &self.work.target
    }
    pub fn body(&self) -> &[u8] {
        &self.work.body
    }
    pub fn forced(&self) -> bool {
        self.work.forced
    }
    /// Whether a header carries a credential that the door fills.
    pub fn sealed(&self) -> bool {
        let mut headers = self.work.headers.iter();
        headers.any(|(_, value)| value.contains('\u{1}'))
    }
    pub fn header_names(&self) -> impl Iterator<Item = &str> {
        self.work.headers.iter().map(|(name, _)| name.as_str())
    }
}

impl fmt::Debug for DoorWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DoorWork")
            .field("capability", &self.capability)
            .field("method", &self.work.method)
            .field("url", &self.work.url)
            .field("target", &self.work.target)
            .field("headers", &self.header_names().collect::<Vec<_>>())
            .field("body", &self.work.body.len())
            .finish()
    }
}

/// A request as it leaves, its credentials filled, lent to the carrier for the call that
/// sends it. Its `Debug` prints no header value.
pub struct Outgoing<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

impl fmt::Debug for Outgoing<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.headers.iter().map(|(name, _)| name).collect();
        f.debug_struct("Outgoing")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &names)
            .finish()
    }
}

/// Why no header was filled, in words without a value.
pub(crate) enum Unfilled {
    /// Another holder has the store. Try again later.
    Busy,
    /// The OAuth credential expired, so the request waits on a refresh.
    Expired(String),
    Refused(String),
}

/// Whether a request carries a credential: the plan's classification of a credentialed fetch
/// (an `Authorization` or `Cookie` header, or a `{secret:…}` substitution, which leaves the
/// engine as a sealed handle), applied to the request's own headers.
pub(crate) fn credentialed(headers: &[(String, String)]) -> bool {
    headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("authorization")
            || name.eq_ignore_ascii_case("cookie")
            || value.contains('\u{1}')
    })
}

/// What a credentialed request's failure says to the engine: its kind, in words that carry
/// nothing the carrier said.
pub(crate) fn scrubbed(kind: FailureKind) -> String {
    match kind {
        FailureKind::Network => "the connection failed; the server may have the request",
        FailureKind::Unsent => "the request was not applied",
        FailureKind::Timeout => "the request timed out",
        FailureKind::Refused => "the request was refused",
        FailureKind::Status => "the server answered the request with an error",
        FailureKind::Decode => "the server's answer could not be read",
    }
    .into()
}

impl<B, D, W> AccountDoor<'_, B, D, W>
where
    B: LeasedBackend + 'static,
    D: StoreDirectory + 'static,
    W: Windows,
{
    /// The engine's HTTP work, sealed. A retired engine's work is never handed out, and none
    /// is while another holder has the store's lease.
    pub fn take_work(&mut self) -> Vec<DoorWork> {
        self.pump();
        self.drain_work()
    }

    pub(crate) fn drain_work(&mut self) -> Vec<DoorWork> {
        if self.contended {
            return Vec::new();
        }
        let generation = self.generation();
        let mut work = std::mem::take(&mut self.work);
        work.retain(|work| work.capability.generation == generation);
        work
    }

    /// Take the shown engines' work, which also releases their calls. A request whose header
    /// carries the login's OAuth credential may be sent again once, after a refresh.
    pub(crate) fn collect_work(&mut self) {
        let capability = self.capabilities();
        let (secret, out) = (&self.config.auth.access_secret, &mut self.work);
        self.stage.each(|engine| {
            let oauth = engine.sealed_handle(secret);
            for work in engine.take_work() {
                let mut capability =
                    capability(work.capability.clone(), credentialed(&work.headers));
                let bearer = oauth.as_ref().is_some_and(|handle| {
                    let mut values = work.headers.iter().map(|(_, value)| value);
                    values.any(|value| value.contains(handle.as_str()))
                });
                capability.resend = bearer.then(|| Resend::new(work.clone()));
                out.push(DoorWork { capability, work });
            }
        });
    }

    #[cfg(feature = "account-actor")]
    pub(crate) fn actor_credential(&self, url: &str) -> bool {
        let origin = |url: &str| exact_auth_oauth::parse_endpoint(url).map(|u| u.origin());
        self.controller.snapshot().state == exact_auth_oauth::AccountState::SignedIn
            && origin(&self.config.auth.issuer).is_some_and(|issuer| Some(issuer) == origin(url))
    }

    /// Queue one grant-checked hop under the calling actor's login. Its answer
    /// resumes the promise. Only the eventual source result spends the engine ticket.
    #[cfg(feature = "account-actor")]
    pub fn actor_fetch(
        &mut self,
        mut capability: DoorCapability,
        method: String,
        mut url: String,
        mut headers: Vec<(String, String)>,
        body: Vec<u8>,
        fetch: ActorFetch,
    ) {
        if !capability.is_actor() || !self.is_live(&capability) {
            return;
        }
        if credentialed(&headers) {
            let _ = fetch.answer.send(Reply::Failed {
                kind: FailureKind::Refused,
                message: "Leave Authorization and Cookie to the account host".into(),
            });
            return;
        }
        if let Some(fragment) = url.find('#') {
            url.truncate(fragment);
        }
        let authenticated = self.actor_credential(&url);
        let Some(engine) = self.stage.asked(&capability.inner) else {
            return;
        };
        if authenticated {
            let Some(handle) = engine.sealed_handle(&self.config.auth.access_secret) else {
                return;
            };
            headers.push(("Authorization".into(), format!("Bearer {handle}")));
        }
        let work = Work {
            capability: capability.inner.clone(),
            target: capability.actor.clone().unwrap(),
            method,
            url,
            headers,
            body,
            forced: true,
            cacheable: false,
        };
        capability.fetch = Some(fetch);
        capability.credentialed = authenticated;
        capability.resend = authenticated.then(|| Resend::new(work.clone()));
        self.work.push(DoorWork { capability, work });
    }

    /// Send `work` through `send`, its credentials filled now: the OAuth credential the
    /// login commits, read through the login, and any other granted name from the app's
    /// typed store. Nothing is sent, and the work is refused, when its login generation has
    /// passed (whoever signed out), or when a handle is not granted, absent, unreadable or
    /// not this engine's: then the engine hears why, with no value. The hand-off is checked
    /// again once every credential is read, against the login record the backing store
    /// persists, under its lease: a session that wrote it meanwhile, through any handle or
    /// process, stops it. The lease is held while `send` runs and let go as it returns, so a
    /// write of the record waits for a hand-off already passed and for nothing else.
    ///
    /// `send` only hands the request off: it gives the filled request to its carrier (a
    /// thread, a queue, a session's task) and returns what collects the answer, without
    /// waiting for any of it or touching the credential store. The host waits on that
    /// afterwards, outside the lease, and passes the answer to [`Self::deliver`].
    ///
    /// `Err` means nothing was sent: the verdict of the refusal the engine heard,
    /// `StaleGeneration` when the work's login has passed, or a request that carries the
    /// login's OAuth credential was cancelled or is no longer admitted by its engine, or
    /// `Delayed` when another holder has the store's lease, at the first read or any after
    /// it, or either credential reader finds the store busy: the door keeps the work, asks to be pumped again soon and hands
    /// it out again once the store is free. `Queued` when the OAuth credential expired before
    /// the request left: it waits on a refresh, as a request answered 401 does.
    pub fn dispatch<R>(
        &mut self,
        work: &DoorWork,
        send: impl FnOnce(&Outgoing<'_>) -> R,
    ) -> Result<R, Verdict> {
        self.follow();
        if self.contended {
            return Err(self.delay(work));
        }
        if !self.is_live(&work.capability) {
            return Err(Verdict::StaleGeneration);
        }
        let resend = work.capability.resend.as_ref();
        let check = resend.is_some();
        #[cfg(feature = "account-actor")]
        let check = check || work.capability.fetch.is_some();
        if resend.is_some_and(Resend::cancelled) || (check && !self.admitted(&work.capability)) {
            return Err(Verdict::StaleGeneration);
        }
        let Some(engine) = self.stage.asked(&work.capability.inner) else {
            return Err(Verdict::StaleGeneration);
        };
        let seal = engine.account_seal().unwrap_or_default().to_owned();
        let turn = self.controller.turn();
        match self.fill(work.work.headers.clone(), &seal, &work.work.url) {
            Ok(headers) => {
                let (mut send, mut sent) = (Some(send), None);
                let out = Outgoing {
                    method: &work.work.method,
                    url: &work.work.url,
                    headers: &headers,
                    body: &work.work.body,
                };
                if let Some(resend) = resend {
                    resend.sent_at(turn);
                }
                let held = self.committed.holding(self.opened, false, &mut || {
                    sent = send.take().map(|send| send(&out));
                });
                match (held, sent) {
                    (Ok(()), Some(sent)) => Ok(sent),
                    (Err(Unheld::Busy), _) => Err(self.delay(work)),
                    _ => Err(Verdict::StaleGeneration),
                }
            }
            Err(Unfilled::Busy) => Err(self.delay(work)),
            Err(Unfilled::Expired(message)) if resend.is_some_and(|resend| !resend.retry()) => {
                let kind = FailureKind::Refused;
                Err(self.park(&work.capability, Reply::Failed { kind, message }, turn))
            }
            Err(Unfilled::Expired(message) | Unfilled::Refused(message)) => {
                let kind = FailureKind::Refused;
                #[cfg(feature = "account-actor")]
                if work.capability.fetch.is_some() {
                    return Err(self.hand_reply(&work.capability, Reply::Failed { kind, message }));
                }
                let engine = self.stage.asked(&work.capability.inner);
                let verdict = engine.map_or(Verdict::StaleGeneration, |engine| {
                    engine.deliver(&work.capability.inner, Reply::Failed { kind, message })
                });
                self.pump();
                Err(verdict)
            }
        }
    }

    /// Fill the handles that the shown engine sealed with `seal`, for a request to `url`.
    pub(crate) fn fill(
        &self,
        headers: Vec<(String, String)>,
        seal: &str,
        url: &str,
    ) -> Result<Vec<(String, String)>, Unfilled> {
        let granted = |name: &str| self.config.grants.iter().any(|g| g == name);
        // A login that another session refreshed since this door read it is busy too.
        let (busy, expired) = (Cell::new(false), Cell::new(false));
        let refreshable = self.controller.can_refresh();
        let read = |name: &str| {
            match name == self.config.auth.access_secret {
                true => self.controller.try_read_for_url(name, url),
                false => self.backend.read_typed(name).map_err(AuthError::from),
            }
            .inspect_err(|error| {
                let moved = *error == AuthError::StaleGeneration && refreshable;
                busy.set(*error == AuthError::StorageBusy || moved);
                expired.set(*error == AuthError::ExpiredToken);
            })
        };
        headers::fill(headers, seal, granted, read).map_err(|message| {
            if busy.get() {
                Unfilled::Busy
            } else if expired.get() {
                Unfilled::Expired(message)
            } else {
                Unfilled::Refused(message)
            }
        })
    }

    /// Keep `work`, unsent, while another holder has the store's lease: the door hands it out
    /// again, and the host pumps again at [`Self::deadline`].
    fn delay(&mut self, work: &DoorWork) -> Verdict {
        self.contended = true;
        self.work.push(work.clone());
        Verdict::Delayed
    }
}

#[test]
fn a_refusal_does_not_claim_the_request_was_unsent() {
    assert_eq!(scrubbed(FailureKind::Refused), "the request was refused");
}
